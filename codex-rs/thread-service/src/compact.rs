use std::sync::Arc;
use std::time::Instant;

use crate::client_common::PromptBuildParams;
use crate::client_common::build_prompt;
#[cfg(test)]
use crate::session::PreviousTurnSettings;
use crate::session::session::Session;
use crate::session::turn::ModelContextQuarantineState;
use crate::session::turn_context::TurnContext;
use crate::util::backoff;
use async_utils::OrCancelExt;
use analytics_api::CompactionEvent;
use analytics_api::CompactionImplementation;
use analytics_api::CompactionPhase;
use analytics_api::CompactionReason;
use analytics_api::CompactionStatus;
use analytics_api::CompactionStrategy;
use analytics_api::CompactionTrigger;
use analytics_api::now_unix_seconds;
use features::Feature;
use turn_items::last_assistant_message_from_turn;
#[cfg(test)]
use turn_items::process_remote_compacted_history;
use turn_items::raw_assistant_output_text_from_item;
use futures::StreamExt;
use hooks::PostCompactHookOutcome;
use hooks::PreCompactHookOutcome;
use hooks::run_post_compact_hooks;
use hooks::run_pre_compact_hooks;
use protocol::error::ProtocolErr;
use protocol::error::ModelContextQuarantineReference;
use protocol::error::ModelInputItemKind;
use protocol::error::ProtocolResult;
use protocol::items::ContextCompactionItem;
use protocol::items::TurnItem;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::models::model_context_item_fingerprint;
use protocol::protocol::ErrorInfo;
use protocol::protocol::CompactedItem;
use protocol::protocol::ErrorEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::ItemCompletedEvent;
use protocol::protocol::RolloutItem;
use protocol::protocol::TurnStartedEvent;
use protocol::protocol::WarningEvent;
use protocol::user_input::UserInput;
use tokio_util::sync::CancellationToken;
use tracing::warn;

pub const SUMMARIZATION_PROMPT: &str = include_str!("../templates/compact/prompt.md");
pub const SUMMARY_PREFIX: &str = include_str!("../templates/compact/summary_prefix.md");
pub(crate) const DEFAULT_COMPACTED_MESSAGE: &str = "Memory-backed checkpoint recorded.";
pub(crate) const COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE: &str = "The thread is still too large for this model's context window after automatic compaction. Reduce recent tool output or switch to a model with a larger context window, then try again.";
pub(crate) const COMPACT_SUMMARY_UNAVAILABLE_MESSAGE: &str = "Compaction finished without a usable summary: the model returned tool-call markup instead of a plain-text handoff summary. The checkpoint was saved, but its summary is unavailable.";

/// Instruction appended to the compact request when the first attempt produced
/// output that cannot be used as a summary. This is a one-shot correction; the
/// compact loop never retries more than once.
pub(crate) const COMPACT_SUMMARY_RETRY_CORRECTION: &str = "Your previous response could not be used as a handoff summary because it contained tool-call markup instead of plain text. Respond again with ONLY a plain-text summary of the conversation using the requested section headings. Do not call tools, do not emit tool-call syntax, and do not include any special tokens.";

/// Controls where the post-compaction context segment includes fresh initial context.
///
/// Compaction is a semantic context rewrite point, so production compaction must install fresh
/// initial context immediately rather than relying on a later ordinary turn to rebuild it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum InitialContextInjection {
    BeforeLastUserMessage,
}

pub(crate) async fn run_inline_auto_compact_task(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    model_context_quarantines: ModelContextQuarantineState,
) -> ProtocolResult<()> {
    run_inline_auto_compact_task_inner(
        sess,
        turn_context,
        client_session,
        initial_context_injection,
        reason,
        phase,
        effective_tool_specs,
        cancellation_token,
        Some(model_context_quarantines),
        /*emit_context_window_error*/ true,
    )
    .await
}

pub(crate) async fn run_inline_auto_compact_task_without_context_window_error_event(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    model_context_quarantines: ModelContextQuarantineState,
) -> ProtocolResult<()> {
    run_inline_auto_compact_task_inner(
        sess,
        turn_context,
        client_session,
        initial_context_injection,
        reason,
        phase,
        effective_tool_specs,
        cancellation_token,
        Some(model_context_quarantines),
        /*emit_context_window_error*/ false,
    )
    .await
}

async fn run_inline_auto_compact_task_inner(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    model_context_quarantines: Option<ModelContextQuarantineState>,
    emit_context_window_error: bool,
) -> ProtocolResult<()> {
    run_inline_auto_compact_task_with_retained_suffix(
        sess,
        turn_context,
        client_session,
        initial_context_injection,
        reason,
        phase,
        Vec::new(),
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
        emit_context_window_error,
    )
    .await
}

pub(crate) async fn run_inline_auto_compact_task_with_retained_suffix(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    model_context_quarantines: Option<ModelContextQuarantineState>,
    emit_context_window_error: bool,
) -> ProtocolResult<()> {
    run_compact_task_inner(
        sess,
        turn_context,
        client_session,
        Vec::new(),
        initial_context_injection,
        CompactionTrigger::Auto,
        reason,
        phase,
        retained_suffix,
        effective_tool_specs,
        cancellation_token,
        emit_context_window_error,
        model_context_quarantines,
    )
    .await?;
    Ok(())
}

pub(crate) async fn run_compact_task(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    input: Vec<UserInput>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    model_context_quarantines: ModelContextQuarantineState,
) -> ProtocolResult<()> {
    let start_event = EventMsg::TurnStarted(TurnStartedEvent {
        turn_id: turn_context.sub_id.clone(),
        started_at: turn_context.turn_timing_state.started_at_unix_secs().await,
        model_context_window: turn_context.model_context_window(),
        collaboration_mode_kind: turn_context.collaboration_mode.mode,
    });
    sess.send_event(&turn_context, start_event).await;
    run_compact_task_inner(
        sess.clone(),
        turn_context,
        client_session,
        input,
        InitialContextInjection::BeforeLastUserMessage,
        CompactionTrigger::Manual,
        CompactionReason::UserRequested,
        CompactionPhase::StandaloneTurn,
        Vec::new(),
        effective_tool_specs,
        cancellation_token,
        /*emit_context_window_error*/ true,
        Some(model_context_quarantines),
    )
    .await?;
    Ok(())
}

async fn run_compact_task_inner(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    input: Vec<UserInput>,
    initial_context_injection: InitialContextInjection,
    trigger: CompactionTrigger,
    reason: CompactionReason,
    phase: CompactionPhase,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    emit_context_window_error: bool,
    model_context_quarantines: Option<ModelContextQuarantineState>,
) -> ProtocolResult<()> {
    let attempt = CompactionAnalyticsAttempt::begin(
        sess.as_ref(),
        turn_context.as_ref(),
        trigger,
        reason,
        CompactionImplementation::Responses,
        phase,
    )
    .await;
    let pre_compact_outcome =
        run_pre_compact_hooks(sess.as_ref(), turn_context.as_ref(), trigger).await;
    match pre_compact_outcome {
        PreCompactHookOutcome::Continue => {}
        PreCompactHookOutcome::Stopped { reason } => {
            let error = reason.unwrap_or_else(|| "PreCompact hook stopped execution".to_string());
            attempt
                .track(sess.as_ref(), CompactionStatus::Interrupted, Some(error))
                .await;
            return Err(ProtocolErr::TurnAborted);
        }
    }
    let result = run_compact_task_with_identity(
        Arc::clone(&sess),
        Arc::clone(&turn_context),
        client_session,
        input,
        initial_context_injection,
        trigger,
        retained_suffix,
        effective_tool_specs,
        cancellation_token,
        emit_context_window_error,
        model_context_quarantines,
    )
    .await;
    let status = compaction_status_from_result(&result);
    let error = result.as_ref().err().map(ToString::to_string);
    attempt.track(sess.as_ref(), status, error).await;
    result.map(|_| ())
}

async fn run_compact_task_with_identity(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    input: Vec<UserInput>,
    initial_context_injection: InitialContextInjection,
    trigger: CompactionTrigger,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    emit_context_window_error: bool,
    model_context_quarantines: Option<ModelContextQuarantineState>,
) -> ProtocolResult<String> {
    let compaction_item = ContextCompactionItem::new();
    let summary_display_id = format!("{}:summary", compaction_item.id);
    let mut compaction_committed = false;
    let recorded_compact_prompt = retained_suffix.is_empty();
    let result = run_compact_task_inner_impl(
        Arc::clone(&sess),
        Arc::clone(&turn_context),
        client_session,
        input,
        initial_context_injection,
        trigger,
        retained_suffix,
        effective_tool_specs,
        cancellation_token,
        emit_context_window_error,
        model_context_quarantines,
        compaction_item.clone(),
        summary_display_id.clone(),
        &mut compaction_committed,
    )
    .await;
    match result {
        Ok(compacted_message) => Ok(compacted_message),
        Err(source) => {
            if !compaction_committed {
                if recorded_compact_prompt {
                    // A non-staged compact records its prompt control item into
                    // history before sampling. If the attempt fails, that item
                    // must not survive: otherwise the next pre-sampling compact
                    // appends another copy and the request body grows on every
                    // retry. Staged recovery installs and restores its own
                    // history at the caller, so it is excluded here.
                    if remove_failed_compact_prompt_control_item(
                        sess.as_ref(),
                        turn_context.compact_prompt(),
                    )
                    .await
                    {
                        sess.recompute_token_usage(turn_context.as_ref()).await;
                    }
                }
                retract_failed_compaction(
                    || {
                        let sess = Arc::clone(&sess);
                        let turn_context = Arc::clone(&turn_context);
                        let item_ids = vec![compaction_item.id.clone(), summary_display_id.clone()];
                        async move {
                            sess.retract_items_durable(
                                turn_context.as_ref(),
                                item_ids,
                                /*require_persistence*/ true,
                            )
                            .await
                        }
                    },
                    &source,
                )
                .await?;
            }
            Err(source)
        }
    }
}

const COMPACT_RETRACTION_ATTEMPTS: u64 = 3;

/// Drops a failed non-staged compact attempt's prompt control item from
/// in-memory history.
///
/// Non-staged compact appends its prompt control item before sampling. Leaving
/// it behind makes every later pre-sampling compact send one more copy, so the
/// request body grows until it exceeds the byte limit forever. A successful
/// compact replaces history and never retains the item, so any copy found here
/// belongs to a failed attempt and is safe to remove.
async fn remove_failed_compact_prompt_control_item(
    sess: &Session,
    compact_prompt: &str,
) -> bool {
    let mut snapshot = sess.clone_in_memory_history_snapshot().await;
    let before = snapshot.items.len();
    snapshot
        .items
        .retain(|item| !is_compact_prompt_control_item(item, compact_prompt));
    if snapshot.items.len() == before {
        return false;
    }
    sess.restore_in_memory_history_snapshot(snapshot).await;
    true
}

async fn retract_failed_compaction<F, Fut>(mut retract: F, source: &ProtocolErr) -> ProtocolResult<()>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ProtocolResult<()>>,
{
    let mut last_error = None;
    for attempt in 1..=COMPACT_RETRACTION_ATTEMPTS {
        match retract().await {
            Ok(()) => return Ok(()),
            Err(error) => {
                warn!(
                    attempt,
                    max_attempts = COMPACT_RETRACTION_ATTEMPTS,
                    compact_error = %source,
                    retraction_error = %error,
                    "failed to durably retract uncommitted compact display items"
                );
                last_error = Some(error);
                if attempt < COMPACT_RETRACTION_ATTEMPTS {
                    tokio::time::sleep(backoff(attempt.min(8))).await;
                }
            }
        }
    }
    let retraction_error = last_error.expect("compact retraction attempted at least once");
    Err(ProtocolErr::DurableCheckpointFailed(format!(
        "compact failed before commit ({source}); failed to retract its provisional display items after {COMPACT_RETRACTION_ATTEMPTS} attempts: {retraction_error}"
    )))
}

#[allow(clippy::too_many_arguments)]
async fn run_compact_task_inner_impl(
    sess: Arc<Session>,
    turn_context: Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    _input: Vec<UserInput>,
    initial_context_injection: InitialContextInjection,
    trigger: CompactionTrigger,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: CancellationToken,
    emit_context_window_error: bool,
    model_context_quarantines: Option<ModelContextQuarantineState>,
    compaction_item: ContextCompactionItem,
    summary_display_id: String,
    compaction_committed: &mut bool,
) -> ProtocolResult<String> {
    let staged_recovery = !retained_suffix.is_empty();
    let manual_compact = matches!(trigger, CompactionTrigger::Manual);

    let initial_input_for_turn = compact_prompt_control_item(turn_context.compact_prompt());
    let started_compaction_item = TurnItem::ContextCompaction(compaction_item.clone());
    sess.emit_turn_item_started(&turn_context, &started_compaction_item)
        .await;
    if !staged_recovery {
        sess.record_conversation_items(
            &turn_context,
            std::slice::from_ref(&initial_input_for_turn),
        )
        .await;
    }

    let mut retries = 0u64;
    // Staged recovery resets `retries` on every successful transport switch, so
    // it needs the same non-resetting budget as ordinary sampling. Non-staged
    // compact keeps its existing behavior: it delegates retries to
    // `run_sampling_request`, which owns the budget for that path.
    let mut staged_retry_budget = staged_recovery
        .then(|| crate::session::turn::RetryBudget::new(turn_context.provider.info().stream_max_retries()));
    // Staged compact retries are one caller-visible request.  Keep this scope
    // outside the retry loop so every isolated sampling attempt shares its id.
    let _staged_logical_request = staged_recovery.then(|| client_session.begin_logical_request());
    // Compact is a provider-continuous phase of the owning logical turn. The strict
    // websocket prefix matcher decides whether the rewritten history can append
    // incrementally; a non-prefix replacement becomes a full create on the same
    // physical connection while preserving the turn-state token.
    client_session.begin_request_transport();
    // Reuse the owning turn's client session so sticky routing and websocket incremental
    // request state match an ordinary Responses request.
    let explicitly_enabled_connectors = std::collections::HashSet::new();
    let turn_diff_tracker = Arc::new(tokio::sync::Mutex::new(
        thread_service_api::TurnDiffTracker::default(),
    ));
    let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
        Arc::clone(&sess) as Arc<dyn thread_service_api::ThreadContextCapability>;
    let compact_tool_inputs = Arc::new(crate::session::turn::TurnToolInputs {
        session_capability: Arc::downgrade(&session_capability),
        mcp_tools: Vec::new(),
        deferred_mcp_tools: Vec::new(),
        discoverable_tools: Vec::new(),
        default_agent_type_description: String::new(),
        expose_model_visible_tools: false,
    });
    let skills_outcome = Some(turn_context.turn_skills.outcome.as_ref());
    let mut isolated_compacted_message = None;
    let mut sampled_compacted_message = None;
    let mut summary_retry_issued = false;
    let summary_placeholder_after_retry;
    let mut retry_correction_input: Option<ResponseItem> = None;
    let (compacted_message, summary_recovered) = loop {
        // The staged recovery loop has no `run_sampling_request` around it, so
        // it shares the turn-level retry watchdog directly: an expired deadline
        // terminates the compact turn with the same typed `RetryLimit` error.
        if staged_recovery
            && (turn_context.retry_watchdog.is_expired() || turn_context.retry_watchdog.tripped())
            && !cancellation_token.is_cancelled()
        {
            return Err(crate::session::turn::retry_budget_exceeded(None));
        }
        let mut turn_input = sess
            .clone_history()
            .await
            .for_prompt(&turn_context.model_info.input_modalities);
        if staged_recovery {
            turn_input.push(initial_input_for_turn.clone());
        }
        // Clone (not take) so a transport-level retry within this compact
        // attempt still carries the correction.
        if let Some(correction) = retry_correction_input.as_ref() {
            turn_input.push(correction.clone());
        }
        let turn_metadata_header = turn_context.turn_metadata_state.current_header_value();
        // A staged compact sampling attempt gets the same turn-level retry
        // bound as ordinary sampling: the watchdog cancels this attempt's
        // child token at the shared deadline, interrupting transport-level
        // retries that have no turn-level loop around them. Non-staged compact
        // delegates to `run_sampling_request`, which registers its own attempt.
        let (_attempt_guard, attempt_cancellation) = if staged_recovery {
            let token = cancellation_token.child_token();
            let guard = turn_context.retry_watchdog.begin_attempt(token.clone());
            (Some(guard), token)
        } else {
            (None, cancellation_token.clone())
        };
        let attempt_result = if staged_recovery {
            match run_isolated_compact_sampling_raw(
                sess.as_ref(),
                turn_context.as_ref(),
                client_session,
                turn_metadata_header.as_deref(),
                turn_input,
                &summary_display_id,
                &attempt_cancellation,
            )
            .await
            {
                Ok(compacted_message) => {
                    isolated_compacted_message = Some(compacted_message);
                    Ok(crate::session::turn::SamplingRequestResult {
                        needs_follow_up: false,
                        last_agent_message: None,
                        finish_turn: false,
                        canonical_assistant_message: None,
                    })
                }
                Err(err) => Err(err),
            }
        } else {
            crate::session::turn::run_sampling_request(crate::session::turn::SamplingRequest {
                tool_inputs_override: Some(Arc::clone(&compact_tool_inputs)),
                sess: Arc::clone(&sess),
                turn_context: Arc::clone(&turn_context),
                turn_store: Arc::clone(&turn_context.extension_data),
                turn_diff_tracker: Arc::clone(&turn_diff_tracker),
                client_session,
                turn_metadata_header: turn_metadata_header.as_deref(),
                input: turn_input,
                explicitly_enabled_connectors: &explicitly_enabled_connectors,
                skills_outcome,
                cancellation_token: cancellation_token.child_token(),
                assistant_message_display_id: sampled_compacted_message
                    .is_none()
                    .then(|| summary_display_id.clone()),
            })
            .await
        };

        match attempt_result {
            Ok(result) => {
                turn_context.retry_watchdog.record_success();
                update_latest_compact_canonical(
                    &mut sampled_compacted_message,
                    result.canonical_assistant_message,
                );
                if result.needs_follow_up {
                    continue;
                }
            }
            Err(ProtocolErr::Interrupted) => return Err(ProtocolErr::Interrupted),
            Err(ProtocolErr::TurnAborted) => {
                // A transport-level retry interrupted by the watchdog surfaces
                // as a cancelled attempt. Only the watchdog (never the user)
                // turns that into a retry-limit failure.
                if staged_recovery
                    && (turn_context.retry_watchdog.tripped()
                        || turn_context.retry_watchdog.is_expired())
                    && !cancellation_token.is_cancelled()
                {
                    return Err(crate::session::turn::retry_budget_exceeded(None));
                }
                return Err(ProtocolErr::TurnAborted);
            }
            Err(e @ ProtocolErr::ContextWindowExceeded) => {
                sess.set_total_tokens_full(turn_context.as_ref()).await;
                if emit_context_window_error && !staged_recovery {
                    send_compact_context_window_error(sess.as_ref(), turn_context.as_ref()).await;
                }
                return Err(e);
            }
            Err(e @ ProtocolErr::InvalidModelInput(_)) => {
                // Invalid structured history is deterministic for the exact
                // outbound compact input. Let the owning turn apply the same
                // source-mapped, bounded quarantine state machine as ordinary
                // sampling instead of consuming transient stream retries.
                if let ProtocolErr::InvalidModelInput(error) = &e
                    && let Some(quarantines) = model_context_quarantines.as_ref()
                    && crate::session::turn::quarantine_recoverable_model_context(
                        sess.as_ref(),
                        turn_context.as_ref(),
                        error,
                        quarantines,
                    )
                    .await
                {
                    continue;
                }
                if manual_compact {
                    let event = EventMsg::Error(e.to_error_event(/*message_prefix*/ None));
                    sess.send_event(&turn_context, event).await;
                }
                return Err(e);
            }
            Err(e) => {
                // Ordinary compact delegates its complete WS/HTTP retry state machine to
                // run_sampling_request. Only isolated staged recovery retries at this layer.
                if !staged_recovery {
                    // A byte-limited compact request is a terminal size failure
                    // the owning turn reports with its own dedicated message, so
                    // don't emit a second, differently-worded error here.
                    if matches!(e, ProtocolErr::RequestBodyTooLarge { .. }) {
                        return Err(e);
                    }
                    let event = EventMsg::Error(e.to_error_event(/*message_prefix*/ None));
                    sess.send_event(&turn_context, event).await;
                    return Err(e);
                }
                if !e.is_retryable() {
                    return Err(e);
                }
                if turn_context.retry_watchdog.is_expired() && !cancellation_token.is_cancelled() {
                    return Err(crate::session::turn::retry_budget_exceeded(
                        e.http_status_code(),
                    ));
                }
                let Some(budget) = staged_retry_budget.as_mut() else {
                    unreachable!("staged retry budget is created for staged recovery");
                };
                if !budget.try_consume() {
                    return Err(crate::session::turn::retry_budget_exceeded(
                        e.http_status_code(),
                    ));
                }
                if turn_context.retry_watchdog.record_failure() {
                    return Err(crate::session::turn::retry_budget_exceeded(
                        e.http_status_code(),
                    ));
                }
                retries = retries.saturating_add(1);
                if (client_session.websocket_probe_active() || retries > 1)
                    && client_session.try_switch_fallback_transport(
                        turn_context.session_telemetry.clone(),
                        turn_context.model_info.clone(),
                    )
                {
                    warn!(
                        retries,
                        error = %e,
                        "compact stream failed on websocket; switching request to fallback transport"
                    );
                    retries = 0;
                    continue;
                }
                if !client_session.fallback_transport_active() {
                    client_session.reset_websocket_session();
                    client_session.begin_request_transport();
                }
                let delay = turn_context
                    .retry_watchdog
                    .clamp_delay(crate::util::capped_backoff(
                        utils_backoff::DEFAULT_RETRY_BASE_DELAY,
                        retries.min(8),
                        utils_backoff::DEFAULT_RETRY_MAX_DELAY,
                    ));
                warn!(
                    retries,
                    ?delay,
                    error = %e,
                    "retryable compact stream failure; rebuilding the request from durable history"
                );
                client_session.approved_note_retry_backoff(retries, delay);
                if turn_context.retry_watchdog.is_expired() && !cancellation_token.is_cancelled() {
                    return Err(crate::session::turn::retry_budget_exceeded(None));
                }
                tokio::select! {
                    _ = cancellation_token.cancelled() => return Err(ProtocolErr::TurnAborted),
                    _ = attempt_cancellation.cancelled() => {
                        if cancellation_token.is_cancelled() {
                            return Err(ProtocolErr::TurnAborted);
                        }
                        if turn_context.retry_watchdog.tripped() {
                            return Err(crate::session::turn::retry_budget_exceeded(None));
                        }
                        return Err(ProtocolErr::TurnAborted);
                    }
                    _ = tokio::time::sleep(delay) => {}
                }
                continue;
            }
        }

        // Sampling for this compact attempt completed. Decide whether the
        // summary is usable, whether a single corrective retry is warranted, or
        // whether to fall back to the existing placeholder.
        let history_snapshot = sess.clone_history().await;
        let history_items = history_snapshot.raw_items();
        let summary_was_contaminated = compact_summary_candidate_was_contaminated(
            isolated_compacted_message.as_deref(),
            sampled_compacted_message.as_deref(),
            history_items,
            turn_context.compact_prompt(),
        );
        let recovered_summary = isolated_compacted_message
            .take()
            .filter(|message| compact_summary_is_recovered(message))
            .or_else(|| {
                sampled_compacted_message
                    .take()
                    .filter(|message| compact_summary_is_recovered(message))
            })
            .or_else(|| {
                compact_turn_final_output(history_items, turn_context.compact_prompt())
                    .filter(|message| compact_summary_is_recovered(message))
            });
        let summary_recovered = recovered_summary.is_some();
        if summary_was_contaminated && !summary_retry_issued {
            summary_retry_issued = true;
            retry_correction_input = Some(compact_retry_correction_item());
            continue;
        }
        summary_placeholder_after_retry = summary_retry_issued && !summary_recovered;
        break (
            recovered_summary.unwrap_or_else(|| DEFAULT_COMPACTED_MESSAGE.to_string()),
            summary_recovered,
        );
    };

    let history_snapshot = sess.clone_history().await;
    let history_items = history_snapshot.raw_items();

    if let PostCompactHookOutcome::Stopped =
        run_post_compact_hooks(sess.as_ref(), turn_context.as_ref(), trigger).await
    {
        return Err(ProtocolErr::TurnAborted);
    }
    let mut fresh_initial_context = sess
        .build_fresh_compact_initial_context(turn_context.as_ref())
        .await?;
    let initial_context_items = match initial_context_injection {
        InitialContextInjection::BeforeLastUserMessage => {
            fresh_initial_context.response_items.clone()
        }
    };
    let mut post_compact_history = vec![
        CompactedItem {
            message: compacted_message.clone(),
            replacement_history: None,
            visible_replacement_history_len: None,
        }
        .into(),
    ];
    post_compact_history.extend(initial_context_items.clone());
    post_compact_history.extend(retained_suffix.clone());
    reconcile_model_context_quarantines(history_items, &mut post_compact_history);
    let post_compact_response_items = persisted_post_compact_response_items(&post_compact_history);
    let compacted_item = persisted_compacted_item(
        compacted_message.clone(),
        post_compact_response_items.clone(),
    );
    // Only a recovered, usable summary is exposed on the marker. When the
    // checkpoint fell back to the placeholder, the marker carries no summary so
    // the UI shows the compaction boundary without fabricating an assistant
    // message from the placeholder text.
    let compaction_item = ContextCompactionItem {
        summary: summary_recovered.then(|| compacted_message.clone()),
        replacement_history: Vec::new(),
        ..compaction_item
    };
    if let Some(effective_tool_specs) = effective_tool_specs {
        let prepared_tools = tool_service_api::create_tools_json_for_responses_api(
            effective_tool_specs,
        )
        .map_err(|err| ProtocolErr::Fatal(format!("failed to prepare compact tool audit: {err}")))?;
        let initialization_item = &mut fresh_initial_context.initialization_display_item;
        let order = initialization_item.sections.len() as u32;
        initialization_item
            .sections
            .push(protocol::items::InjectedContextSection {
                id: Some(format!("{}:{order}", initialization_item.id)),
                kind: "tools".to_string(),
                channel: Some("developer".to_string()),
                placement: Some("initialContext".to_string()),
                order: Some(order),
                label: "Tools".to_string(),
                text: serde_json::to_string_pretty(&prepared_tools).map_err(|err| {
                    ProtocolErr::Fatal(format!("failed to serialize compact tool audit: {err}"))
                })?,
                structured: Some(protocol::protocol::InitContextStructured::Tools {
                    tools: crate::session::tool_facts(&prepared_tools),
                }),
            });
        initialization_item.preview = format!(
            "{} context sections and {} tool specifications captured at compaction",
            initialization_item.sections.len().saturating_sub(1),
            prepared_tools.len()
        );
        if let Some(snapshot) = fresh_initial_context
            .reference_context_item
            .init_context_snapshot
            .as_mut()
        {
            snapshot.prepared_display_item = Some(initialization_item.clone());
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.injection_reason = initialization_item.injection_reason.clone();
                // The prepared display item already carries the sections; keep
                // the envelope identity only so the payload is not stored twice.
                assembly.sections = Vec::new();
            }
        }
    }
    let reference_context_item = Some(fresh_initial_context.reference_context_item);
    let initialization_event = EventMsg::ItemCompleted(ItemCompletedEvent {
        thread_id: sess.conversation_id,
        turn_id: turn_context.sub_id.clone(),
        item: TurnItem::InjectedContext(fresh_initial_context.initialization_display_item),
        completed_at_ms: crate::turn_timing::now_unix_timestamp_ms(),
    });
    sess.replace_compacted_history_with_context_fact(
        post_compact_history,
        post_compact_response_items,
        reference_context_item,
        compacted_item,
        RolloutItem::EventMsg(initialization_event.clone()),
        fresh_initial_context.user_instructions,
    )
    .await?;
    *compaction_committed = true;
    sess.recompute_token_usage(&turn_context).await;

    sess.emit_turn_item_completed(&turn_context, TurnItem::ContextCompaction(compaction_item))
        .await;
    sess.deliver_event_raw(protocol::protocol::Event {
        id: turn_context.sub_id.clone(),
        msg: initialization_event,
    })
    .await;
    // Surface the unusable-summary outcome only after the checkpoint has been
    // committed, so a later failure does not emit a misleading warning.
    if summary_placeholder_after_retry {
        sess.send_event(
            &turn_context,
            EventMsg::Warning(WarningEvent {
                message: COMPACT_SUMMARY_UNAVAILABLE_MESSAGE.to_string(),
            }),
        )
        .await;
    }
    let warning = EventMsg::Warning(WarningEvent {
        message: "Heads up: Long threads and multiple compactions can cause the model to be less accurate. Start a new thread when possible to keep threads small and targeted.".to_string(),
    });
    sess.send_event(&turn_context, warning).await;
    Ok(compacted_message)
}

fn persisted_post_compact_response_items(
    post_compact_history: &[ResponseItem],
) -> Vec<ResponseItem> {
    post_compact_history.iter().skip(1).cloned().collect()
}

fn persisted_compacted_item(
    message: String,
    replacement_history: Vec<ResponseItem>,
) -> CompactedItem {
    CompactedItem {
        message,
        replacement_history: Some(replacement_history),
        visible_replacement_history_len: None,
    }
}

fn reconcile_model_context_quarantines(
    previous_history: &[ResponseItem],
    replacement_history: &mut Vec<ResponseItem>,
) {
    let replacement_snapshot = replacement_history.clone();
    replacement_history.retain(|item| {
        let Some(target) = quarantine_target(item) else {
            return true;
        };
        replacement_snapshot
            .iter()
            .any(|candidate| compact_item_belongs_to_target(candidate, &target))
    });

    let quarantines = previous_history
        .iter()
        .filter_map(|item| quarantine_target(item).map(|target| (target, item.clone())));
    for (target, quarantine) in quarantines {
        let target_survives = replacement_history
            .iter()
            .any(|item| compact_item_belongs_to_target(item, &target));
        let marker_survives = replacement_history.iter().any(|item| {
            matches!(
                item,
                ResponseItem::ModelContextQuarantine {
                    target: marker_target,
                    ..
                } if marker_target == &target
            )
        });
        if target_survives && !marker_survives {
            replacement_history.push(quarantine);
        }
    }
}

fn quarantine_target(item: &ResponseItem) -> Option<ModelContextQuarantineReference> {
    let ResponseItem::ModelContextQuarantine { target, .. } = item else {
        return None;
    };
    Some(target.clone())
}

fn compact_item_belongs_to_target(
    item: &ResponseItem,
    target: &ModelContextQuarantineReference,
) -> bool {
    let (kind, call_id) = match target {
        ModelContextQuarantineReference::ToolTransaction { kind, call_id } => (*kind, call_id),
        ModelContextQuarantineReference::ModelItem {
            kind, fingerprint, ..
        } => {
            return compact_item_kind(item) == Some(*kind)
                && model_context_item_fingerprint(item).as_deref() == Some(fingerprint.as_str());
        }
    };
    match (kind, item) {
        (
            ModelInputItemKind::FunctionCall,
            ResponseItem::FunctionCall {
                call_id: item_call_id,
                ..
            },
        )
        | (
            ModelInputItemKind::CustomToolCall,
            ResponseItem::CustomToolCall {
                call_id: item_call_id,
                ..
            },
        )
        | (
            ModelInputItemKind::FunctionCall | ModelInputItemKind::LocalShellCall,
            ResponseItem::FunctionCallOutput {
                call_id: item_call_id,
                ..
            },
        )
        | (
            ModelInputItemKind::CustomToolCall,
            ResponseItem::CustomToolCallOutput {
                call_id: item_call_id,
                ..
            },
        ) => item_call_id == call_id,
        (
            ModelInputItemKind::ToolSearchCall,
            ResponseItem::ToolSearchCall {
                call_id: Some(item_call_id),
                ..
            },
        ) => item_call_id == call_id,
        (
            ModelInputItemKind::LocalShellCall,
            ResponseItem::LocalShellCall {
                call_id: Some(item_call_id),
                ..
            },
        ) => item_call_id == call_id,
        (
            ModelInputItemKind::ToolSearchCall,
            ResponseItem::ToolSearchOutput {
                call_id: Some(item_call_id),
                ..
            },
        ) => item_call_id == call_id,
        _ => false,
    }
}

fn compact_item_kind(item: &ResponseItem) -> Option<ModelInputItemKind> {
    match item {
        ResponseItem::FunctionCall { .. } => Some(ModelInputItemKind::FunctionCall),
        ResponseItem::ToolSearchCall { .. } => Some(ModelInputItemKind::ToolSearchCall),
        ResponseItem::CustomToolCall { .. } => Some(ModelInputItemKind::CustomToolCall),
        ResponseItem::LocalShellCall { .. } => Some(ModelInputItemKind::LocalShellCall),
        _ => None,
    }
}

// Only the isolated-sampling tests call this wrapper directly; production
// compact sampling goes through `run_isolated_compact_sampling_raw` so it can
// decide whether to retry on an unusable summary.
#[cfg(test)]
pub(crate) async fn run_isolated_compact_sampling(
    sess: &Session,
    turn_context: &TurnContext,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    turn_metadata_header: Option<&str>,
    input: Vec<ResponseItem>,
    summary_display_id: &str,
    cancellation_token: &CancellationToken,
) -> ProtocolResult<String> {
    let raw = run_isolated_compact_sampling_raw(
        sess,
        turn_context,
        client_session,
        turn_metadata_header,
        input,
        summary_display_id,
        cancellation_token,
    )
    .await?;
    Ok(compact_summary_or_placeholder(&raw))
}

/// Runs one isolated compact sampling request and returns the raw assistant
/// output, even when it is not a usable summary. Callers that need to decide
/// whether to retry use this variant; the plain [`run_isolated_compact_sampling`]
/// keeps the historical "summary or placeholder" contract.
pub(crate) async fn run_isolated_compact_sampling_raw(
    sess: &Session,
    turn_context: &TurnContext,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    turn_metadata_header: Option<&str>,
    input: Vec<ResponseItem>,
    summary_display_id: &str,
    cancellation_token: &CancellationToken,
) -> ProtocolResult<String> {
    let mut usage = sess.begin_cache_request(
        &turn_context.sub_id,
        client_session.create_usage_observation(),
        cancellation_token,
    ).await?;
    let result = run_isolated_compact_sampling_inner(
        sess,
        turn_context,
        client_session,
        turn_metadata_header,
        input,
        summary_display_id,
        usage.observer(),
    )
    // The isolated sampling request owns its own HTTP retry loop, whose
    // backoff can now wait up to the shared 10min ceiling. Cancellation must
    // interrupt that wait just like the ordinary sampling path does, so the
    // caller can abort a staged compact while it is retrying.
    .or_cancel(cancellation_token)
    .await
    .map_err(|_| ProtocolErr::TurnAborted)?;
    if usage.finish() {
        sess.publish_cache_usage(&turn_context.sub_id).await;
    }
    result
}

async fn run_isolated_compact_sampling_inner(
    sess: &Session,
    turn_context: &TurnContext,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    turn_metadata_header: Option<&str>,
    input: Vec<ResponseItem>,
    summary_display_id: &str,
    usage_observer: Option<Arc<dyn model_service_api::ModelUsageObserver>>,
) -> ProtocolResult<String> {
    let base_instructions = protocol::models::BaseInstructions {
        text: sess.base_instructions_for_turn(turn_context).await,
    };
    let prompt = build_prompt(PromptBuildParams {
        input,
        tools: Vec::new(),
        parallel_tool_calls: false,
        base_instructions,
        personality: turn_context.personality,
        output_schema: turn_context.final_output_json_schema.clone(),
        output_schema_strict: false,
    });
    let inference_trace = sess.services.rollout_thread_trace.inference_trace_context(
        turn_context.sub_id.as_str(),
        turn_context.model_info.slug.as_str(),
        turn_context.provider.info().name.as_str(),
    );
    let retry_observer: model_service_api::SharedRequestRetryObserver = Arc::new(
        crate::retry_watchdog::RetryWatchdogObserver::new(Arc::clone(
            &turn_context.retry_watchdog,
        )),
    );
    let mut stream = client_session
        .stream_responses(model_service_api::TurnModelRequest {
            usage_observer,
            request: model_service_api::ResponsesModelRequest {
                input: prompt.input,
                tools: prompt.tools,
                prepared_tools_json: None,
                parallel_tool_calls: prompt.parallel_tool_calls,
                base_instructions: prompt.base_instructions,
                personality: prompt.personality,
                output_schema: prompt.output_schema,
                output_schema_strict: prompt.output_schema_strict,
                model: Some(turn_context.model_info.slug.clone()),
                reasoning_effort: turn_context.reasoning_effort.clone(),
                reasoning_summary: turn_context.reasoning_summary,
                service_tier: crate::session::turn::model_service_tier(
                    turn_context.config.service_tier.as_deref(),
                ),
                verbosity: None,
                turn_metadata_header: turn_metadata_header.map(ToOwned::to_owned),
            },
            model_info: turn_context.model_info.clone(),
            session_telemetry: turn_context.session_telemetry.clone(),
            turn_metadata_header: turn_metadata_header.map(ToOwned::to_owned),
            inference_trace,
            request_retry_observer: Some(retry_observer),
        })
        .await
        .map_err(model_service_api::ModelRequestError::into_codex_err)?;

    let mut assistant_output = String::new();
    let mut summary_started = false;
    let mut summary_completed = false;
    let mut canonical_assistant_message_selected = false;
    let mut active_item_is_canonical_summary = false;
    let mut received_business_output = false;
    let mut retry_timer_disarmed = false;
    let mut reasoning_included = None;
    let mut summary_stream = CompactSummaryStreamGuard::default();
    while let Some(event) = stream.next().await {
        let event = event.map_err(model_service_api::ModelRequestError::into_codex_err).map_err(|err| {
            crate::session::turn::non_replayable_after_business_output(
                err,
                received_business_output,
            )
        })?;
        // A real stream content event pauses the retry timer so a long
        // generation is not interrupted; a later failure resumes the same
        // bounded streak.
        if !retry_timer_disarmed && model_response_event_is_stream_content(&event) {
            turn_context.retry_watchdog.note_stream_open();
            retry_timer_disarmed = true;
        }
        received_business_output |= matches!(
            &event,
            model_service_api::ModelResponseEvent::ItemDone { .. }
                | model_service_api::ModelResponseEvent::ItemAdded { .. }
                | model_service_api::ModelResponseEvent::OutputTextDelta { .. }
                | model_service_api::ModelResponseEvent::ToolCallInputDelta { .. }
                | model_service_api::ModelResponseEvent::ReasoningSummaryDelta { .. }
                | model_service_api::ModelResponseEvent::ReasoningContentDelta { .. }
                | model_service_api::ModelResponseEvent::ReasoningSummaryPartAdded { .. }
        );
        match event {
            model_service_api::ModelResponseEvent::ItemAdded { item } => {
                active_item_is_canonical_summary =
                    response_item_is_projectable_compact_summary(&item)
                        && !canonical_assistant_message_selected;
                if active_item_is_canonical_summary {
                    canonical_assistant_message_selected = true;
                }
                if active_item_is_canonical_summary
                    && let Some(text) = raw_assistant_output_text_from_item(&item)
                {
                    assistant_output = text;
                    summary_stream = CompactSummaryStreamGuard::default();
                    if !assistant_output.trim().is_empty()
                        && !compact_summary_is_usable(&assistant_output)
                    {
                        summary_stream.suppress();
                    }
                    // Announce on item-added only for usable text (non-streamed
                    // case) or empty text (streaming deltas follow). A non-empty
                    // unusable item (for example tool-call markup) is never
                    // announced, so a placeholder is never projected.
                    if !summary_started
                        && (compact_summary_is_usable(&assistant_output)
                            || assistant_output.trim().is_empty())
                    {
                        let started_text = if compact_summary_is_usable(&assistant_output) {
                            assistant_output.clone()
                        } else {
                            String::new()
                        };
                        emit_compact_summary_started(
                            sess,
                            turn_context,
                            summary_display_id,
                            started_text,
                        )
                        .await;
                        summary_started = true;
                    }
                }
            }
            model_service_api::ModelResponseEvent::ItemDone { item } => {
                let item_is_canonical_summary = active_item_is_canonical_summary
                    || (response_item_is_projectable_compact_summary(&item)
                        && !canonical_assistant_message_selected);
                active_item_is_canonical_summary = false;
                if item_is_canonical_summary {
                    canonical_assistant_message_selected = true;
                }
                if item_is_canonical_summary
                    && let Some(text) = raw_assistant_output_text_from_item(&item)
                {
                    if compact_summary_is_usable(&text) {
                        if !summary_started {
                            emit_compact_summary_started(
                                sess,
                                turn_context,
                                summary_display_id,
                                String::new(),
                            )
                            .await;
                            summary_started = true;
                        }
                        if let Some(delta) = summary_stream.finish(&text) {
                            emit_compact_summary_delta(
                                sess,
                                turn_context,
                                summary_display_id,
                                delta,
                            )
                            .await;
                        }
                        assistant_output = text;
                        if !summary_completed {
                            emit_compact_summary_completed(
                                sess,
                                turn_context,
                                summary_display_id,
                                assistant_output.clone(),
                            )
                            .await;
                            summary_completed = true;
                        }
                    } else {
                        // Unusable output (for example tool-call markup) is
                        // never projected as a summary. The caller decides
                        // whether to retry or fall back to the placeholder; the
                        // raw text is preserved so it can detect contamination.
                        summary_stream.suppress();
                    }
                }
            }
            model_service_api::ModelResponseEvent::OutputTextDelta { delta } => {
                if !active_item_is_canonical_summary {
                    continue;
                }
                assistant_output.push_str(&delta);
                let emit = summary_stream.push(&delta);
                if !emit.is_empty() {
                    if !summary_started {
                        emit_compact_summary_started(
                            sess,
                            turn_context,
                            summary_display_id,
                            String::new(),
                        )
                        .await;
                        summary_started = true;
                    }
                    emit_compact_summary_delta(
                        sess,
                        turn_context,
                        summary_display_id,
                        emit,
                    )
                    .await;
                }
            }
            model_service_api::ModelResponseEvent::Completed {
                response_id,
                token_usage,
                ..
            } => {
                sess.record_token_usage_info(turn_context, token_usage.as_ref(), reasoning_included)
                    .await;
                if sess.enabled(Feature::ResponsesWebsocketResponseProcessed) {
                    client_session.send_response_processed(&response_id).await;
                }
                if let Some(delta) = summary_stream.finish(&assistant_output) {
                    if !summary_started {
                        emit_compact_summary_started(
                            sess,
                            turn_context,
                            summary_display_id,
                            String::new(),
                        )
                        .await;
                        summary_started = true;
                    }
                    emit_compact_summary_delta(
                        sess,
                        turn_context,
                        summary_display_id,
                        delta,
                    )
                    .await;
                }
                if compact_summary_is_usable(&assistant_output) {
                    if !summary_started {
                        emit_compact_summary_started(
                            sess,
                            turn_context,
                            summary_display_id,
                            String::new(),
                        )
                        .await;
                    }
                    if !summary_completed {
                        emit_compact_summary_completed(
                            sess,
                            turn_context,
                            summary_display_id,
                            assistant_output.clone(),
                        )
                        .await;
                    }
                } else if summary_started {
                    // A partially streamed summary turned out to be unusable
                    // (for example tool-call markup appeared after some plain
                    // text). Retract the provisional preview so the compaction
                    // marker alone represents the checkpoint.
                    retract_compact_summary_display(sess, turn_context, summary_display_id).await;
                }
                return Ok(assistant_output);
            }
            model_service_api::ModelResponseEvent::ServerReasoningIncluded { included } => {
                reasoning_included = Some(included);
            }
            model_service_api::ModelResponseEvent::Created
            | model_service_api::ModelResponseEvent::ServerModel { .. }
            | model_service_api::ModelResponseEvent::ModelVerifications { .. }
            | model_service_api::ModelResponseEvent::ToolCallInputDelta { .. }
            | model_service_api::ModelResponseEvent::ReasoningSummaryDelta { .. }
            | model_service_api::ModelResponseEvent::ReasoningContentDelta { .. }
            | model_service_api::ModelResponseEvent::ReasoningSummaryPartAdded { .. }
            | model_service_api::ModelResponseEvent::RateLimits { .. }
            | model_service_api::ModelResponseEvent::ModelsEtag { .. } => {}
        }
    }

    Err(crate::session::turn::non_replayable_after_business_output(
        ProtocolErr::Stream(
            "compact stream closed before response.completed".to_string(),
            None,
        ),
        received_business_output,
    ))
}

fn response_item_is_projectable_compact_summary(item: &ResponseItem) -> bool {
    matches!(
        item,
        ResponseItem::Message { role, phase, .. }
            if role == "assistant"
                && !matches!(phase, Some(protocol::models::MessagePhase::Commentary))
    )
}

pub(crate) fn compact_summary_is_usable(text: &str) -> bool {
    !text.trim().is_empty() && !compact_summary_contains_tool_marker(text)
}

/// Maps raw sampled output to the durable compacted message. Unusable output
/// (including tool-call markup) becomes the existing placeholder.
#[cfg(test)]
pub(crate) fn compact_summary_or_placeholder(raw: &str) -> String {
    if compact_summary_is_usable(raw) {
        raw.to_string()
    } else {
        DEFAULT_COMPACTED_MESSAGE.to_string()
    }
}

/// Like [`compact_summary_is_usable`], but also rejects the placeholder text.
/// Used when deciding whether a compact attempt actually recovered a real
/// handoff summary (the placeholder is usable-shaped but not a real summary).
pub(crate) fn compact_summary_is_recovered(text: &str) -> bool {
    text != DEFAULT_COMPACTED_MESSAGE && compact_summary_is_usable(text)
}

/// Returns the one-shot correction item appended to the retried compact
/// request. It is a developer message so it steers the model without pretending
/// to be user intent or a fresh conversation turn.
pub(crate) fn compact_retry_correction_item() -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: COMPACT_SUMMARY_RETRY_CORRECTION.to_string(),
        }],
        phase: None,
    }
}

/// True when the compact sampling produced non-empty text that the usability
/// guard rejects (for example a tool-call markup stream). This distinguishes a
/// retryable "wrong shape" result from an empty/absent output.
fn compact_summary_candidate_was_contaminated(
    isolated_message: Option<&str>,
    sampled_message: Option<&str>,
    history_items: &[ResponseItem],
    compact_prompt: &str,
) -> bool {
    let is_contaminated = |text: &str| !text.trim().is_empty() && !compact_summary_is_usable(text);
    isolated_message.is_some_and(is_contaminated)
        || sampled_message.is_some_and(is_contaminated)
        || compact_turn_final_output(history_items, compact_prompt)
            .as_deref()
            .is_some_and(is_contaminated)
}

fn compact_summary_contains_tool_marker(text: &str) -> bool {
    text.contains("<｜｜") || contains_ascii_special_token(text)
}

/// Best-effort retraction of a provisional (started/streamed but not completed)
/// compact summary preview. Used when a streamed summary ends up unusable so the
/// compaction marker alone represents the checkpoint.
async fn retract_compact_summary_display(
    sess: &Session,
    turn_context: &TurnContext,
    summary_display_id: &str,
) {
    if let Err(error) = sess
        .retract_items_durable(
            turn_context,
            vec![summary_display_id.to_string()],
            /*require_persistence*/ false,
        )
        .await
    {
        warn!(
            error = %error,
            "failed to retract unusable compact summary display"
        );
    }
}

#[derive(Default)]
pub(crate) struct CompactSummaryStreamGuard {
    pending: String,
    suppressed: bool,
}

impl CompactSummaryStreamGuard {
    pub(crate) fn push(&mut self, delta: &str) -> String {
        if self.suppressed {
            return String::new();
        }
        self.pending.push_str(delta);
        if self.pending.contains("<｜｜") || contains_ascii_special_token(&self.pending) {
            self.suppress();
            return String::new();
        }
        let split = summary_stream_safe_prefix_len(&self.pending);
        self.pending.drain(..split).collect()
    }

    pub(crate) fn finish(&mut self, full_text: &str) -> Option<String> {
        if self.suppressed || !compact_summary_is_usable(full_text) {
            self.suppress();
            return None;
        }
        let split = summary_stream_safe_prefix_len(&self.pending);
        self.pending.drain(..split);
        (!self.pending.is_empty()).then(|| std::mem::take(&mut self.pending))
    }

    pub(crate) fn filter_parsed(
        &mut self,
        mut parsed: turn_items::ParsedAssistantTextDelta,
    ) -> turn_items::ParsedAssistantTextDelta {
        if self.suppressed {
            return turn_items::ParsedAssistantTextDelta::default();
        }
        self.pending.push_str(&parsed.visible_text);
        if self.pending.contains("<｜｜") || contains_ascii_special_token(&self.pending) {
            self.suppress();
            return turn_items::ParsedAssistantTextDelta::default();
        }
        let split = summary_stream_safe_prefix_len(&self.pending);
        let held = self.pending.split_off(split);
        let emit = std::mem::replace(&mut self.pending, held);
        parsed.visible_text = emit;
        parsed
    }

    pub(crate) fn flush_pending(&mut self) -> String {
        if self.suppressed {
            return String::new();
        }
        std::mem::take(&mut self.pending)
    }

    pub(crate) fn suppress(&mut self) {
        self.pending.clear();
        self.suppressed = true;
    }

    #[cfg(test)]
    pub(crate) fn is_suppressed(&self) -> bool {
        self.suppressed
    }
}

fn summary_stream_safe_prefix_len(text: &str) -> usize {
    for marker_prefix in ["<｜", "<|", "<"] {
        if text.ends_with(marker_prefix) {
            return text.len() - marker_prefix.len();
        }
    }
    if let Some(open_index) = text.rfind("<|")
        && !text[open_index + 2..].contains("|>")
        && text.len() - open_index <= MAX_ASCII_TOKEN_HOLDBACK
        && {
            let tail = &text[open_index + 2..];
            ascii_token_could_still_match(tail)
                || tail
                    .strip_suffix('|')
                    .is_some_and(ascii_token_could_still_match)
        }
    {
        return open_index;
    }
    text.len()
}

const MAX_ASCII_TOKEN_HOLDBACK: usize = 32;

fn ascii_token_could_still_match(token_prefix: &str) -> bool {
    let token_prefix = token_prefix.trim_start_matches('/');
    if token_prefix.is_empty() {
        return true;
    }
    token_prefix.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'_' | b'.' | b'/' | b':' | b'-')
        })
        && ASCII_SPECIAL_TOKEN_PREFIXES
            .iter()
            .any(|prefix| {
                prefix.starts_with(token_prefix) || token_prefix.starts_with(prefix)
            })
}

/// Whether a model stream event proves the response body actually started.
///
/// Header-derived metadata events do not; they must not disarm the retry
/// watchdog before real content arrives.
fn model_response_event_is_stream_content(
    event: &model_service_api::ModelResponseEvent,
) -> bool {
    !matches!(
        event,
        model_service_api::ModelResponseEvent::Created
            | model_service_api::ModelResponseEvent::ServerModel { .. }
            | model_service_api::ModelResponseEvent::ModelVerifications { .. }
            | model_service_api::ModelResponseEvent::ServerReasoningIncluded { .. }
            | model_service_api::ModelResponseEvent::RateLimits { .. }
            | model_service_api::ModelResponseEvent::ModelsEtag { .. }
    )
}

async fn emit_compact_summary_delta(
    sess: &Session,
    turn_context: &TurnContext,
    summary_display_id: &str,
    delta: String,
) {
    sess.send_event(
        turn_context,
        EventMsg::AgentMessageContentDelta(
            protocol::protocol::AgentMessageContentDeltaEvent {
                thread_id: sess.conversation_id.to_string(),
                turn_id: turn_context.sub_id.clone(),
                item_id: summary_display_id.to_string(),
                delta,
            },
        ),
    )
    .await;
}

const ASCII_SPECIAL_TOKEN_PREFIXES: &[&str] = &[
    "tool",
    "endoftext",
    "channel",
    "start_header_id",
    "end_header_id",
    "eot_id",
    "fim_",
    "file_separator",
    "begin_of_text",
    "end_of_text",
    "im_start",
    "im_end",
];

fn contains_ascii_special_token(text: &str) -> bool {
    let mut remaining = text;
    while let Some(open_index) = remaining.find("<|") {
        let after_open = &remaining[open_index + 2..];
        if let Some(close_index) = after_open.find("|>") {
            let token = &after_open[..close_index];
            let token_shaped = !token.is_empty()
                && token.bytes().all(|byte| {
                    byte.is_ascii_alphanumeric()
                        || matches!(byte, b'_' | b'.' | b'/' | b':' | b'-')
                });
            let known_token = ASCII_SPECIAL_TOKEN_PREFIXES
                .iter()
                .any(|prefix| token.trim_start_matches('/').starts_with(prefix));
            if token_shaped && known_token {
                return true;
            }
        }
        remaining = after_open;
    }
    false
}

fn compact_summary_turn_item(id: &str, text: String) -> TurnItem {
    TurnItem::AgentMessage(protocol::items::AgentMessageItem {
        id: id.to_string(),
        content: vec![protocol::items::AgentMessageContent::Text { text }],
        phase: None,
        memory_citation: None,
    })
}

async fn emit_compact_summary_started(
    sess: &Session,
    turn_context: &TurnContext,
    id: &str,
    text: String,
) {
    sess.emit_turn_item_started(turn_context, &compact_summary_turn_item(id, text))
        .await;
}

async fn emit_compact_summary_completed(
    sess: &Session,
    turn_context: &TurnContext,
    id: &str,
    text: String,
) {
    sess.emit_turn_item_completed(turn_context, compact_summary_turn_item(id, text))
        .await;
}

pub(crate) async fn send_compact_context_window_error(sess: &Session, turn_context: &TurnContext) {
    let event = EventMsg::Error(ErrorEvent {
        message: COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE.to_string(),
        codex_error_info: Some(ErrorInfo::ContextWindowExceeded),
    });
    sess.send_event(turn_context, event).await;
}

fn compact_turn_final_output(
    history_items: &[ResponseItem],
    compact_prompt: &str,
) -> Option<String> {
    let prompt_index = history_items
        .iter()
        .rposition(|item| is_compact_prompt_control_item(item, compact_prompt))?;
    let compact_turn_items = history_items.get(prompt_index + 1..)?;
    last_assistant_message_from_turn(compact_turn_items)
}

fn compact_prompt_control_item(compact_prompt: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: compact_prompt.to_string(),
        }],
        phase: None,
    }
}

pub(crate) fn is_compact_prompt_control_item(item: &ResponseItem, compact_prompt: &str) -> bool {
    matches!(
        item,
        ResponseItem::Message { role, content, .. }
            if role == "developer"
                && content.iter().any(|content_item| matches!(
                    content_item,
                    ContentItem::InputText { text } if text == compact_prompt
                ))
    )
}

pub(crate) struct CompactionAnalyticsAttempt {
    thread_id: String,
    turn_id: String,
    trigger: CompactionTrigger,
    reason: CompactionReason,
    implementation: CompactionImplementation,
    phase: CompactionPhase,
    active_context_tokens_before: i64,
    started_at: u64,
    start_instant: Instant,
}

impl CompactionAnalyticsAttempt {
    pub(crate) async fn begin(
        sess: &Session,
        turn_context: &TurnContext,
        trigger: CompactionTrigger,
        reason: CompactionReason,
        implementation: CompactionImplementation,
        phase: CompactionPhase,
    ) -> Self {
        let active_context_tokens_before = sess.get_total_token_usage().await;
        Self {
            thread_id: sess.conversation_id.to_string(),
            turn_id: turn_context.sub_id.clone(),
            trigger,
            reason,
            implementation,
            phase,
            active_context_tokens_before,
            started_at: now_unix_seconds(),
            start_instant: Instant::now(),
        }
    }

    pub(crate) async fn track(
        self,
        sess: &Session,
        status: CompactionStatus,
        error: Option<String>,
    ) {
        let active_context_tokens_after = sess.get_total_token_usage().await;
        sess.services
            .analytics_events_client
            .track_compaction(CompactionEvent {
                thread_id: self.thread_id,
                turn_id: self.turn_id,
                trigger: self.trigger,
                reason: self.reason,
                implementation: self.implementation,
                phase: self.phase,
                strategy: CompactionStrategy::Memento,
                status,
                error,
                active_context_tokens_before: self.active_context_tokens_before,
                active_context_tokens_after,
                started_at: self.started_at,
                completed_at: now_unix_seconds(),
                duration_ms: Some(
                    u64::try_from(self.start_instant.elapsed().as_millis()).unwrap_or(u64::MAX),
                ),
            });
    }
}

pub(crate) fn compaction_status_from_result<T>(result: &ProtocolResult<T>) -> CompactionStatus {
    match result {
        Ok(_) => CompactionStatus::Completed,
        Err(ProtocolErr::Interrupted | ProtocolErr::TurnAborted) => CompactionStatus::Interrupted,
        Err(_) => CompactionStatus::Failed,
    }
}

pub(crate) fn collect_user_messages(items: &[ResponseItem]) -> Vec<std::borrow::Cow<'_, str>> {
    context_manager::collect_compaction_user_messages(items, Some(SUMMARY_PREFIX))
}

pub(crate) fn is_summary_message(message: &str) -> bool {
    context_manager::is_compaction_summary_message(message, Some(SUMMARY_PREFIX))
}

#[cfg(test)]
fn prepend_initial_context_to_memory_checkpoint_history(
    mut compacted_history: Vec<ResponseItem>,
    initial_context: Vec<ResponseItem>,
) -> Vec<ResponseItem> {
    let mut refreshed = initial_context;
    refreshed.append(&mut compacted_history);
    refreshed
}

#[cfg(test)]
pub(crate) async fn process_compacted_history(
    sess: &Session,
    turn_context: &TurnContext,
    compacted_history: Vec<ResponseItem>,
    initial_context_injection: InitialContextInjection,
) -> Vec<ResponseItem> {
    let initial_context = match initial_context_injection {
        InitialContextInjection::BeforeLastUserMessage => {
            sess.build_initial_context(turn_context).await
        }
    };

    process_remote_compacted_history(compacted_history, initial_context)
}

fn update_latest_compact_canonical(latest: &mut Option<String>, candidate: Option<String>) {
    if candidate.is_some() {
        *latest = candidate;
    }
}

#[cfg(test)]
#[path = "compact_tests.rs"]
mod tests;
