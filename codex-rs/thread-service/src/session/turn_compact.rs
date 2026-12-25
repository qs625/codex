use super::*;

#[cfg(test)]
use std::sync::LazyLock;
use crate::compact::run_inline_auto_compact_task;
use crate::compact::run_inline_auto_compact_task_with_retained_suffix;
use crate::state::InMemoryHistorySnapshot;
use hooks::PendingInputRecord;
use protocol::models::ResponseInputItem;
use utils_output_truncation::approx_token_count;

const MAX_SUFFIX_STAGED_COMPACT_ATTEMPTS: usize = 64;

#[cfg(test)]
type AutoCompactTestHook = Arc<
    dyn Fn(&Session, &TurnContext, CompactionReason, CompactionPhase) -> Option<ProtocolResult<bool>>
        + Send
        + Sync
        + 'static,
>;

#[cfg(test)]
static AUTO_COMPACT_TEST_HOOK: LazyLock<std::sync::Mutex<Option<AutoCompactTestHook>>> =
    LazyLock::new(|| std::sync::Mutex::new(None));

#[cfg(test)]
pub(crate) struct AutoCompactTestHookGuard;

#[cfg(test)]
impl Drop for AutoCompactTestHookGuard {
    fn drop(&mut self) {
        *AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned") = None;
    }
}

#[cfg(test)]
pub(crate) fn set_auto_compact_test_hook(hook: AutoCompactTestHook) -> AutoCompactTestHookGuard {
    *AUTO_COMPACT_TEST_HOOK
        .lock()
        .expect("auto compact test hook mutex poisoned") = Some(hook);
    AutoCompactTestHookGuard
}

pub(super) async fn run_pre_sampling_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    auto_compact_trigger: Option<AutoCompactTrigger>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<()> {
    let usage_before_compaction = sess.compact_token_usage_estimate(turn_context).await;
    let _ = maybe_run_previous_model_inline_compact(
        sess,
        turn_context,
        client_session,
        &usage_before_compaction,
        auto_compact_trigger,
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
    )
    .await?;
    let compact_usage = sess.compact_token_usage_estimate(turn_context).await;
    let total_usage_tokens = compact_usage.total_tokens;
    let token_limit_reached =
        auto_compact_trigger.is_some_and(|trigger| trigger.is_reached_by(total_usage_tokens));
    // Guard the send itself: a byte-limited endpoint can reject a body whose
    // token count is still under the token threshold, so the pre-turn decision
    // must consider bytes too instead of discovering the limit from a 413.
    let byte_limit_reached = turn_context
        .model_info
        .auto_compact_byte_limit()
        .is_some_and(|limit| limit > 0 && compact_usage.wire_bytes >= limit);
    if token_limit_reached || byte_limit_reached {
        trace_auto_compact_trigger(
            sess, turn_context, CompactTriggerBoundary::PreTurn,
            &compact_usage, auto_compact_trigger, None, None, None,
        );
        let _ = run_auto_compact(
            sess,
            turn_context,
            client_session,
            InitialContextInjection::BeforeLastUserMessage,
            CompactionReason::ContextLimit,
            CompactionPhase::PreTurn,
            effective_tool_specs,
            cancellation_token,
            model_context_quarantines,
        )
        .await?;
    }
    Ok(())
}

pub(super) fn pending_input_exceeds_context_window(
    pending_input: &PendingInputRecord,
    turn_context: &TurnContext,
) -> bool {
    match pending_input {
        PendingInputRecord::UserMessage { content, .. } => {
            user_input_exceeds_context_window(content, turn_context)
        }
        PendingInputRecord::ConversationItem { .. }
        | PendingInputRecord::GoalContext { .. }
        | PendingInputRecord::InterAgentCommunication { .. } => false,
    }
}

pub(crate) fn user_input_exceeds_context_window(
    input: &[UserInput],
    turn_context: &TurnContext,
) -> bool {
    let Some(context_window) = turn_context.model_context_window() else {
        return false;
    };
    estimate_user_input_tokens(input).is_some_and(|tokens| tokens > context_window)
}

/// Visible suffix appended to the latest user input when it is shortened to fit
/// the model's context window. Kept short so it still fits a tiny window.
pub(super) const TRUNCATED_CURRENT_INPUT_NOTICE: &str =
    "\n[truncated: message exceeded the model's context window]";

fn prefix_by_chars(text: &str, chars: usize) -> &str {
    text.char_indices()
        .nth(chars)
        .map_or(text, |(index, _)| &text[..index])
}

/// Shortens the latest text input until the whole turn input fits half of the
/// model's context window, appending a visible truncation notice to the
/// shortened text. Half the window leaves room for the compacted summary,
/// initial context and tools once the turn is sampled, so a truncated message
/// cannot by itself push the request back over the window.
///
/// Only the last `UserInput::Text` part is touched: earlier parts of the same
/// message and every other history item stay intact. Returns `true` when the
/// input was shortened and now fits; `false` when there is nothing truncatable
/// (no text part, or even the notice alone does not fit) so the caller keeps
/// the terminal context-window error as the fallback.
pub(super) fn truncate_oversized_user_input(
    input: &mut [UserInput],
    turn_context: &TurnContext,
) -> bool {
    let Some(context_window) = turn_context.model_context_window().filter(|window| *window > 0)
    else {
        return false;
    };
    let budget = (context_window / 2).max(1);
    if !user_input_exceeds_context_window(input, turn_context) {
        return false;
    }
    let Some(index) = input
        .iter()
        .rposition(|item| matches!(item, UserInput::Text { .. }))
    else {
        return false;
    };
    let original_text = match &input[index] {
        UserInput::Text { text, .. } => text.clone(),
        _ => unreachable!("index points at a text input"),
    };
    if original_text.is_empty() {
        return false;
    }
    let fits = |candidate: &str| {
        let mut probe = input.to_vec();
        if let UserInput::Text { text, .. } = &mut probe[index] {
            *text = candidate.to_string();
        }
        estimate_user_input_tokens(&probe).is_some_and(|tokens| tokens <= budget)
    };
    let notice = TRUNCATED_CURRENT_INPUT_NOTICE;
    if !fits(notice) {
        return false;
    }
    let total_chars = original_text.chars().count();
    let (mut lo, mut hi) = (0usize, total_chars);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let candidate = format!("{}{notice}", prefix_by_chars(&original_text, mid));
        if fits(&candidate) {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let prefix = prefix_by_chars(&original_text, lo);
    let prefix_bytes = prefix.len();
    let truncated = format!("{prefix}{notice}");
    if let UserInput::Text {
        text,
        text_elements,
    } = &mut input[index]
    {
        *text = truncated;
        // Rich-input spans that pointed into the removed tail no longer map to
        // the shortened buffer.
        text_elements.retain(|element| element.byte_range.end <= prefix_bytes);
    }
    true
}

/// Shortens an oversized pending user message in place and rebuilds its
/// projected response item/provenance from the shortened content.
pub(super) fn truncate_oversized_pending_input(
    pending_input: &mut PendingInputRecord,
    turn_context: &TurnContext,
) -> bool {
    let PendingInputRecord::UserMessage {
        content,
        response_item,
        model_input_provenance,
        ..
    } = pending_input
    else {
        return false;
    };
    if !truncate_oversized_user_input(content.as_mut_slice(), turn_context) {
        return false;
    }
    let projected = model_input::project_user_input(content.clone());
    *response_item = projected.response_input_item.into();
    *model_input_provenance = projected.model_input_provenance;
    true
}

pub(in crate::session) fn estimate_user_input_tokens(input: &[UserInput]) -> Option<i64> {
    if input.is_empty() {
        return Some(0);
    }
    // The prompt projection compresses inline images, so estimate that same
    // form: build the real projection (which also turns `LocalImage` into an
    // inline image) and compress it exactly like `ContextManager::for_prompt`
    // does. This is a throwaway in-memory projection; the raw `UserInput` is
    // what gets recorded into the rollout, so nothing here changes durable
    // bytes.
    let input_item: ResponseInputItem =
        model_input::response_input_item_from_user_input(input.to_vec());
    let mut response_item: ResponseItem = input_item.into();
    context_manager::compress_inline_images(std::slice::from_mut(&mut response_item));
    estimate_response_item_tokens(&response_item)
}

pub(in crate::session) fn estimate_response_item_tokens(
    response_item: &ResponseItem,
) -> Option<i64> {
    let serialized = serde_json::to_string(response_item).ok()?;
    Some(i64::try_from(approx_token_count(&serialized)).unwrap_or(i64::MAX))
}

pub(crate) async fn send_controlled_context_window_error(
    sess: &Session,
    turn_context: &TurnContext,
    message: &str,
) {
    sess.send_event(
        turn_context,
        EventMsg::Error(ErrorEvent {
            message: message.to_string(),
            codex_error_info: Some(ErrorInfo::ContextWindowExceeded),
        }),
    )
    .await;
}

pub(crate) async fn send_request_body_too_large_error(
    sess: &Session,
    turn_context: &TurnContext,
    bytes: usize,
    limit: usize,
) {
    sess.send_event(
        turn_context,
        EventMsg::Error(ErrorEvent {
            message: format!(
                "request body is {bytes} bytes, over the configured {limit} byte limit, and \
                 compaction could not bring it below the limit (a single oversized item, such \
                 as a tool output or system prompt, cannot be fixed by compacting history)"
            ),
            codex_error_info: Some(ErrorInfo::BadRequest),
        }),
    )
    .await;
}

/// Ends the turn for an unrecoverable request-body size failure.
///
/// The turn is marked terminal so `RegularTask` cannot restart it, and the
/// error is surfaced at most once per consecutive run of identical failures.
pub(crate) async fn send_terminal_request_body_too_large_error(
    sess: &Session,
    turn_context: &TurnContext,
    bytes: usize,
    limit: usize,
) {
    use crate::turn_state::TerminalSizeFailureKind;
    use crate::turn_state::TerminalSizeFailureReport;

    if sess
        .mark_current_turn_terminal_size_failure(TerminalSizeFailureKind::RequestBodyTooLarge)
        .await
        == TerminalSizeFailureReport::Suppress
    {
        return;
    }
    send_request_body_too_large_error(sess, turn_context, bytes, limit).await;
}

/// Ends the turn for a local-proxy 413 that compaction could not get under the
/// proxy's request-body limit.
///
/// Shares the request-body size-failure terminal state with
/// `send_terminal_request_body_too_large_error`, but keeps the original 413
/// response so the user sees the existing local-proxy size message instead of
/// the "configured byte limit" wording.
pub(crate) async fn send_terminal_local_proxy_body_limit_error(
    sess: &Session,
    turn_context: &TurnContext,
    error: protocol::error::UnexpectedResponseError,
) {
    use crate::turn_state::TerminalSizeFailureKind;
    use crate::turn_state::TerminalSizeFailureReport;

    if sess
        .mark_current_turn_terminal_size_failure(TerminalSizeFailureKind::RequestBodyTooLarge)
        .await
        == TerminalSizeFailureReport::Suppress
    {
        return;
    }
    let event = EventMsg::Error(ProtocolErr::LocalProxyBodyLimit(error).to_error_event(None));
    sess.send_event(turn_context, event).await;
}

/// Ends the turn for an unrecoverable context-window failure.
pub(crate) async fn send_terminal_context_window_error(
    sess: &Session,
    turn_context: &TurnContext,
    message: &str,
) {
    use crate::turn_state::TerminalSizeFailureKind;
    use crate::turn_state::TerminalSizeFailureReport;

    if sess
        .mark_current_turn_terminal_size_failure(TerminalSizeFailureKind::ContextWindowExceeded)
        .await
        == TerminalSizeFailureReport::Suppress
    {
        return;
    }
    send_controlled_context_window_error(sess, turn_context, message).await;
}

pub(crate) async fn replay_turn_scoped_injections_after_auto_compact(
    sess: &Session,
    turn_context: &TurnContext,
    turn_scoped_injections: &[ResponseItem],
) {
    if turn_scoped_injections.is_empty() {
        return;
    }
    let history = sess.clone_history().await;
    let missing_injections: Vec<ResponseItem> = turn_scoped_injections
        .iter()
        .filter(|item| !history.raw_items().contains(item))
        .cloned()
        .collect();
    if missing_injections.is_empty() {
        return;
    }
    sess.record_conversation_items(turn_context, &missing_injections)
        .await;
}

/// Runs pre-sampling compaction against the previous model when switching to a smaller
/// context-window model.
///
/// Returns `Ok(true)` when compaction ran successfully, `Ok(false)` when compaction was skipped
/// because the model/context-window preconditions were not met, and `Err(_)` only when compaction
/// was attempted and failed.
async fn maybe_run_previous_model_inline_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    compact_usage: &context_manager::TokenUsageEstimate,
    auto_compact_trigger: Option<AutoCompactTrigger>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    let Some(previous_turn_settings) = sess.previous_turn_settings().await else {
        return Ok(false);
    };
    // The previous model may no longer resolve (for example its configured
    // context window is now rejected). Downshift compaction is an optimization,
    // so skip it instead of failing the turn for the current model.
    let previous_model_turn_context = match turn_context
        .with_model(previous_turn_settings.model, &sess.services.model_service)
        .await
    {
        Ok(turn_context) => Arc::new(turn_context),
        Err(err) => {
            tracing::warn!(
                error = %err,
                "skipping previous-model inline compaction: previous model info unavailable"
            );
            return Ok(false);
        }
    };

    let Some(old_context_window) = previous_model_turn_context.model_context_window() else {
        return Ok(false);
    };
    let Some(new_context_window) = turn_context.model_context_window() else {
        return Ok(false);
    };
    let should_run = auto_compact_trigger
        .is_some_and(|trigger| trigger.is_reached_by(compact_usage.total_tokens))
        && previous_model_turn_context.model_info.slug != turn_context.model_info.slug
        && old_context_window > new_context_window;
    if should_run {
        trace_auto_compact_trigger(
            sess, turn_context, CompactTriggerBoundary::ModelDownshift,
            compact_usage, auto_compact_trigger, None, Some(old_context_window), None,
        );
        let _ = run_auto_compact(
            sess,
            &previous_model_turn_context,
            client_session,
            InitialContextInjection::BeforeLastUserMessage,
            CompactionReason::ModelDownshift,
            CompactionPhase::PreTurn,
            effective_tool_specs,
            cancellation_token,
            model_context_quarantines,
        )
        .await?;
        return Ok(true);
    }
    Ok(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CompactTriggerBoundary {
    PreTurn,
    PostSampling,
    ContextWindowError,
    ModelDownshift,
}

impl CompactTriggerBoundary {
    fn label(self) -> &'static str {
        match self {
            Self::PreTurn => "pre_turn_threshold",
            Self::PostSampling => "post_sampling_threshold",
            Self::ContextWindowError => "context_window_error",
            Self::ModelDownshift => "model_downshift",
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn trace_auto_compact_trigger(
    sess: &Session,
    turn_context: &TurnContext,
    boundary: CompactTriggerBoundary,
    usage: &context_manager::TokenUsageEstimate,
    trigger: Option<AutoCompactTrigger>,
    follow_up: Option<(bool, bool)>,
    previous_effective_window: Option<i64>,
    recovery_trim_items: Option<usize>,
) {
    if !model_service::ProviderPhase::enabled() {
        return;
    }
    let model = &turn_context.model_info;
    let last = usage.last_api_usage.as_ref();
    // Reaching an auto-compact boundary is a normal, expected lifecycle event
    // once a turn's context grows; it is opt-in diagnostics, not a failure.
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "auto_compact_trigger",
        thread_id = %sess.thread_id(),
        turn_id = %turn_context.sub_id,
        reason = boundary.label(),
        raw_context_window = model.context_window,
        max_context_window = model.max_context_window,
        resolved_context_window = model.resolved_context_window(),
        effective_context_window = turn_context.model_context_window(),
        previous_effective_context_window = previous_effective_window,
        auto_compact_ratio = turn_context.config.model_auto_compact_ratio,
        threshold = trigger.map(AutoCompactTrigger::token_count),
        threshold_reached = trigger.map(|trigger| trigger.is_reached_by(usage.total_tokens)),
        auto_compact_byte_limit = model.auto_compact_byte_limit(),
        byte_limit_reached = model
            .auto_compact_byte_limit()
            .is_some_and(|limit| limit > 0 && usage.wire_bytes >= limit),
        model_visible_bytes = usage.total_bytes,
        request_wire_bytes = usage.wire_bytes,
        total_usage_tokens = usage.total_tokens,
        last_usage_total_tokens = last.map(|usage| usage.total_tokens),
        last_usage_input_tokens = last.map(|usage| usage.input_tokens),
        last_usage_output_tokens = last.map(|usage| usage.output_tokens),
        last_usage_reasoning_tokens = last.map(|usage| usage.reasoning_output_tokens),
        added_history_estimated_tokens = usage.added_history_tokens,
        added_reasoning_tokens = usage.added_reasoning_tokens,
        server_reasoning_included = usage.server_reasoning_included,
        server_reasoning_coverage = ?usage.server_reasoning_coverage,
        model_needs_follow_up = follow_up.map(|(model, _)| model),
        has_pending_input = follow_up.map(|(_, pending)| pending),
        needs_follow_up = follow_up.map(|(model, pending)| model || pending),
        recovery_trim_items,
        ui_picker_denominator = "unknown",
    );
}

/// Diagnostic-only full-history token estimate for the post-sampling trace.
///
/// The estimate walks and serializes the entire history, so gate off must not
/// acquire the state lock or do that work. `compact_usage` remains the
/// authoritative input for auto-compact decisions and is computed regardless.
pub(super) async fn estimated_token_count_for_diagnostics(
    sess: &Session,
    turn_context: &TurnContext,
) -> Option<i64> {
    if !model_service::ProviderPhase::enabled() {
        return None;
    }
    sess.get_estimated_token_count(turn_context).await
}

#[cfg(test)]
mod compact_trigger_trace_tests {
    use super::*;
    use std::io::Write;
    use std::sync::Mutex;

    #[derive(Clone)]
    struct Capture(Arc<Mutex<Vec<u8>>>);

    impl Write for Capture {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
    }

    #[tokio::test]
    #[serial_test::serial(compact_trigger_trace)]
    #[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
    async fn compact_trigger_trace_gate_and_four_reasons() {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        struct Reset(std::path::PathBuf);
        impl Drop for Reset {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
                model_service::initialize_provider_phase_trace(&self.0);
            }
        }
        let _reset = Reset(home.path().to_path_buf());
        model_service::initialize_provider_phase_trace(home.path());
        let (sess, tc) = crate::session::tests::make_session_and_context().await;
        let sess = Arc::new(sess);
        let tc = Arc::new(tc);
        // A diagnostic-off recovery must not even wait for the usage lock.
        let held = sess.state.lock().await;
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            trace_context_window_recovery(&sess, &tc, 0),
        ).await.expect("disabled diagnostic must not read history");
        // Same contract for the post-sampling diagnostic estimate: with the gate
        // off it must return None without touching the held state lock.
        let estimate = tokio::time::timeout(
            std::time::Duration::from_millis(100),
            estimated_token_count_for_diagnostics(&sess, &tc),
        ).await.expect("disabled diagnostic must not walk history");
        assert_eq!(estimate, None);
        drop(held);

        let bytes = Arc::new(Mutex::new(Vec::new()));
        let writer = Capture(Arc::clone(&bytes));
        let subscriber = tracing_subscriber::fmt()
            .without_time().with_ansi(false)
            .with_writer(move || writer.clone()).finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let usage = context_manager::TokenUsageEstimate {
            total_tokens: 450_000,
            total_bytes: 3_400_000,
            wire_bytes: 3_400_000,
            last_api_usage: Some(protocol::protocol::TokenUsage {
                input_tokens: 240_000, output_tokens: 10_000, total_tokens: 250_000,
                ..Default::default()
            }),
            added_history_tokens: 190_000,
            added_reasoning_tokens: 10_000,
            server_reasoning_included: false,
            server_reasoning_coverage: None,
        };
        trace_auto_compact_trigger(
            &sess, &tc, CompactTriggerBoundary::PreTurn, &usage, None, None, None, None,
        );
        assert!(bytes.lock().unwrap().is_empty());
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_provider_phase_trace(home.path());
        // No threshold means a real pre-sampling decision does not compact/log.
        let mut client = sess.services.model_client_api.create_turn_client().await.unwrap();
        let quarantines: ModelContextQuarantineState =
            Arc::new(tokio::sync::Mutex::new(HashSet::new()));
        run_pre_sampling_compact(
            &sess, &tc, &mut *client, None, None, &CancellationToken::new(), &quarantines,
        ).await.unwrap();
        assert!(bytes.lock().unwrap().is_empty());
        let trigger = AutoCompactPolicy::resolve(Some(0.9)).unwrap().trigger(Some(500_000));
        run_pre_sampling_compact(
            &sess, &tc, &mut *client, trigger, None, &CancellationToken::new(), &quarantines,
        ).await.unwrap();
        assert!(bytes.lock().unwrap().is_empty());

        // A byte limit alone must be able to trigger compaction even when the
        // token threshold is not reached: a byte-limited endpoint rejects on
        // size, not on tokens. This asserts the decision predicate directly,
        // because a byte-limited `TurnContext` cannot be cloned here.
        let byte_limit = 1_000_000i64;
        let token_trigger_unreached =
            AutoCompactPolicy::resolve(Some(0.9)).unwrap().trigger(Some(5_000_000));
        assert!(
            token_trigger_unreached
                .is_some_and(|trigger| !trigger.is_reached_by(usage.total_tokens)),
            "fixture must keep the token threshold unreached so only bytes can trigger"
        );
        assert!(
            byte_limit > 0 && usage.total_bytes >= byte_limit,
            "the fixture's byte count must exceed the configured byte limit"
        );
        assert!(
            usage.total_bytes < 8 * 1024 * 1024,
            "the fixture must stay under a typical proxy body limit, which is why \
             only a byte-aware trigger can catch it"
        );

        for boundary in [
            CompactTriggerBoundary::PreTurn,
            CompactTriggerBoundary::PostSampling,
            CompactTriggerBoundary::ModelDownshift,
        ] {
            trace_auto_compact_trigger(
                &sess, &tc, boundary, &usage, trigger,
                Some((false, true)), Some(800_000), None,
            );
        }
        trace_context_window_recovery(&sess, &tc, 2).await;
        let text = String::from_utf8(bytes.lock().unwrap().clone()).unwrap();
        assert_eq!(text.matches("event=\"auto_compact_trigger\"").count(), 4);
        for reason in ["pre_turn_threshold", "post_sampling_threshold",
                       "model_downshift", "context_window_error"] {
            assert!(text.contains(reason));
        }
        for fact in ["threshold=450000", "last_usage_total_tokens=250000",
                     "added_history_estimated_tokens=190000", "added_reasoning_tokens=10000",
                     "previous_effective_context_window=800000",
                     "ui_picker_denominator=\"unknown\"", "recovery_trim_items=2",
                     "model_visible_bytes=3400000", "byte_limit_reached=false"] {
            assert!(text.contains(fact), "missing {fact}: {text}");
        }
    }

    /// The suffix-trimmed compact attempt must not serialize the bodies when the
    /// provider-phase diagnostic is off. The closure is the only place the
    /// `serde_json::to_vec` walk lives, so a gate-off run must never call it.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn suffix_trimmed_sent_bytes_skips_serialization_when_gate_is_off() {
        let home = tempfile::tempdir().unwrap();
        struct Reset(std::path::PathBuf);
        impl Drop for Reset {
            fn drop(&mut self) {
                // The test writes the marker below; drop it before re-init so
                // the process-wide provider gate returns to off instead of
                // leaking "on" into later tests in this binary.
                let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
                model_service::initialize_provider_phase_trace(&self.0);
            }
        }
        let _reset = Reset(home.path().to_path_buf());
        // Gate off (no marker file).
        model_service::initialize_provider_phase_trace(home.path());
        let mut calls = 0;
        let bytes = suffix_trimmed_sent_bytes(|| {
            calls += 1;
            1234
        });
        assert_eq!(bytes, None, "gate off must report no measurement");
        assert_eq!(calls, 0, "gate off must not run the serialization closure");

        // Gate on: the marker must contain exactly b"1".
        let flag = home.path().join("diagnostics/provider-phase-trace.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_provider_phase_trace(home.path());
        let mut calls = 0;
        let bytes = suffix_trimmed_sent_bytes(|| {
            calls += 1;
            1234
        });
        assert_eq!(bytes, Some(1234), "gate on must return the measured bytes");
        assert_eq!(calls, 1, "gate on must run the closure exactly once");

        // Dropping the guard must delete the marker and re-initialize the
        // process-wide gate back to off, so it cannot pollute later tests.
        drop(_reset);
        assert!(
            !flag.exists(),
            "the provider-phase marker must be removed on drop"
        );
        assert!(
            !model_service::ProviderPhase::enabled(),
            "the provider gate must return to off after the test"
        );
    }
}

#[cfg(all(test, target_os = "macos"))]
pub(super) mod recovery_snapshot_tests {
    use super::*;
    use protocol::models::ContentItem;
    use std::sync::Mutex;
    use tokio::sync::Notify;

    tokio::task_local! {
        static PROBE: Arc<Probe>;
    }

    #[derive(Default)]
    struct Probe {
        rows: Mutex<Vec<serde_json::Value>>,
        reached: Notify,
        release: Notify,
    }

    // Only inspect the two explicitly marked payload buffers. Do not count an
    // inline ResponseItem/Value shell as another payload allocation.
    fn selected(snapshot: &InMemoryHistorySnapshot) -> serde_json::Value {
        unsafe extern "C" {
            fn malloc_size(ptr: *const std::ffi::c_void) -> usize;
        }
        let text = snapshot.items.iter().find_map(|item| match item {
            ResponseItem::Message { content, .. } => content.iter().find_map(|item| match item {
                ContentItem::InputText { text } if text.starts_with("recovery-measure:") => Some(text),
                _ => None,
            }),
            _ => None,
        }).expect("marked message");
        let value = snapshot.reference_context_item.as_ref().unwrap()
            .final_output_json_schema.as_ref().unwrap()["description"].as_str().unwrap();
        // SAFETY: both pointers are bases of nonempty, live heap String buffers
        // allocated by the system allocator on this macOS test target.
        let (text_allocated, value_allocated) = unsafe {
            (malloc_size(text.as_ptr().cast()), malloc_size(value.as_ptr().cast()))
        };
        serde_json::json!({
            "snapshot_ptr": snapshot as *const _ as usize,
            "text_ptr": text.as_ptr() as usize, "text_len": text.len(),
            "text_capacity": text.capacity(), "text_malloc_size": text_allocated,
            "value_ptr": value.as_ptr() as usize, "value_len": value.len(),
            "value_malloc_size": value_allocated,
            "typed": (&snapshot.items, &snapshot.reference_context_item, snapshot.compact_window_start),
        })
    }

    pub(in crate::session::turn) fn observe_original(snapshot: &InMemoryHistorySnapshot) {
        let _ = PROBE.try_with(|probe| {
            probe.rows.lock().unwrap().push(serde_json::json!({
                "kind": "original", "selected": selected(snapshot),
            }));
        });
    }

    pub(super) async fn pause_attempt(snapshot: &InMemoryHistorySnapshot, trim: usize) {
        if let Ok(probe) = PROBE.try_with(Arc::clone) {
            probe.rows.lock().unwrap().push(serde_json::json!({
                "kind": "attempt", "trim": trim, "selected": selected(snapshot),
            }));
            probe.reached.notify_one();
            probe.release.notified().await;
        }
    }

    struct Client {
        provider: String,
        requests: usize,
        new_input_session: Option<Arc<Session>>,
        always_overflow: bool,
    }
    impl model_service_api::ModelTurnClientApi for Client {
        fn provider(&self) -> Option<&str> { Some(&self.provider) }
        fn replace_prepared_request(&mut self, _: model_service_api::PreparedModelProviderRequest) -> bool { true }
        fn begin_request_transport(&mut self) {}
        fn fallback_transport_active(&self) -> bool { false }
        fn reset_websocket_session(&mut self) {}
        fn send_response_processed<'a>(&'a self, _: &'a str) -> model_service_api::ModelFuture<'a, ()> {
            Box::pin(async {})
        }
        fn prewarm_websocket(&mut self, _: model_service_api::TurnModelRequest)
            -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
            Box::pin(async { Ok(()) })
        }
        fn stream_responses(&mut self, _: model_service_api::TurnModelRequest)
            -> model_service_api::ModelFuture<'_, Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>> {
            self.requests += 1;
            let overflow = self.always_overflow || self.requests == 1
                || (self.requests == 3 && self.new_input_session.is_some());
            let new_input = (self.requests == 2).then(|| self.new_input_session.clone()).flatten();
            Box::pin(async move {
                if let Some(session) = new_input {
                    session.mailbox.send(
                        crate::PendingInputItem::from(message("new accepted input".into())),
                    );
                }
                if overflow {
                    Err(model_service_api::ModelRequestError::context_window_exceeded())
                } else {
                    Ok(Box::pin(futures::stream::iter([Ok(
                        model_service_api::ModelResponseEvent::Completed {
                            response_id: "recovery-measure".into(), token_usage: None,
                            // Pending input itself keeps the turn alive. A
                            // model-requested follow-up can defer its admission.
                            source_usage: Default::default(), end_turn: Some(true),
                        },
                    )])) as model_service_api::ModelResponseStream)
                }
            })
        }
        fn try_switch_fallback_transport(&mut self, _: session_telemetry_api::SharedSessionTelemetry,
            _: protocol::openai_models::ModelInfo) -> bool { false }
    }

    fn message(text: String) -> ResponseItem {
        ResponseItem::Message {
            id: None, role: "user".into(),
            content: vec![ContentItem::InputText { text }], phase: None,
        }
    }

    // All cases drive the real run_turn call site, not a clone/borrow simulation.
    async fn controlled_case(outcome: &str) {
        tokio::time::timeout(
            std::time::Duration::from_secs(30),
            drive_controlled_case(outcome),
        ).await.expect("entire controlled recovery must finish within 30 seconds");
    }

    #[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
    async fn drive_controlled_case(outcome: &str) {
        let (session, mut context, rx) = crate::session::tests::make_session_and_context_with_rx().await;
        let mut raw_session = Arc::try_unwrap(session).ok().expect("fixture has one strong owner");
        raw_session.self_weak.take();
        let _rollout = crate::session::tests::attach_thread_persistence(&mut raw_session).await;
        let session = Arc::new(raw_session);
        session.self_weak.set(Arc::downgrade(&session)).ok().unwrap();
        Arc::get_mut(&mut context).unwrap().session = Arc::downgrade(&session);
        Arc::get_mut(&mut context).unwrap().final_output_json_schema = Some(serde_json::json!({
            "type": "string", "description": "v".repeat(64 * 1024),
        }));
        let reference = session.reference_context_item_for_turn(&context).await;
        session.state.lock().await.replace_history_with_compact_window_start(
            vec![message(format!("recovery-measure:{}", "x".repeat(256 * 1024))),
                 message("retained suffix".into())],
            Some(reference), None,
        );
        let quarantine = outcome == "quarantine";
        if quarantine {
            session.state.lock().await.history.record_items(
                &[ResponseItem::FunctionCall {
                    id: None, name: "fixture".into(), namespace: None,
                    arguments: "{}".into(), call_id: "recovery-poison".into(),
                }, ResponseItem::FunctionCallOutput {
                    call_id: "recovery-poison".into(),
                    output: protocol::models::FunctionCallOutputPayload::from_text("fixture output".into()),
                }],
                utils_output_truncation::TruncationPolicy::Bytes(4096),
            );
        }
        let target = Arc::as_ptr(&session) as usize;
        let success = matches!(outcome, "success" | "new_input" | "quarantine" | "bounded_retry");
        let error = outcome == "error";
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let hook_attempts = Arc::clone(&attempts);
        let _guard = set_auto_compact_test_hook(Arc::new(move |sess, _, reason, phase| {
            if sess as *const _ as usize != target { return None; }
            if !matches!(reason, CompactionReason::ContextLimit)
                || !matches!(phase, CompactionPhase::MidTurn) { return Some(Ok(false)); }
            let attempt = hook_attempts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if quarantine && attempt == 0 {
                return Some(Err(ProtocolErr::InvalidModelInput(protocol::error::InvalidModelInputError {
                    message: "controlled invalid item".into(),
                    error_type: Some("invalid_request_error".into()),
                    code: Some("invalid_value".into()),
                    param: Some("input[2].arguments".into()), input_index: Some(2),
                    source: Some(protocol::error::ModelInputItemReference {
                        kind: protocol::error::ModelInputItemKind::FunctionCall,
                        call_id: "recovery-poison".into(),
                    }),
                })));
            }
            if error { return Some(Err(ProtocolErr::ContextWindowExceeded)); }
            if success {
                let mut state = sess.state.try_lock().unwrap();
                let mut replacement = state.history.raw_items().iter().filter(|item| matches!(
                    item, ResponseItem::Message { .. } | ResponseItem::ModelContextQuarantine { .. }
                )).cloned().collect::<Vec<_>>();
                replacement.push(message("compacted".into()));
                state.replace_in_memory_history_for_compact_prefix(replacement);
                Some(Ok(false))
            } else {
                Some(Err(ProtocolErr::TurnAborted))
            }
        }));
        let probe = Arc::new(Probe::default());
        let token = CancellationToken::new();
        let client = Client {
            provider: context.config.model_provider_id.clone(), requests: 0,
            new_input_session: (outcome == "new_input").then(|| Arc::clone(&session)),
            always_overflow: outcome == "bounded_retry",
        };
        let mut task = Box::pin(PROBE.scope(Arc::clone(&probe), run_turn(
            Arc::clone(&session), Arc::clone(&context), Arc::clone(&context.extension_data),
            vec![UserInput::Text { text: "current input".into(), text_elements: vec![] }],
            false, Some(Box::new(client)), token.clone(),
        )));
        tokio::select! {
            _ = &mut task => {
                let mut events = Vec::new();
                while let Ok(event) = rx.try_recv() { events.push(event); }
                panic!("turn ended before controlled await: {events:?}");
            }
            _ = probe.reached.notified() => {}
        }
        let rows = probe.rows.lock().unwrap().clone();
        assert_eq!(rows.len(), 2);
        let original = &rows[0]["selected"];
        let attempt = &rows[1]["selected"];
        assert!(original["typed"] == attempt["typed"], "original/attempt typed equality");
        let expect_clone = std::env::var("MORPHEUS_RECOVERY_EXPECT_CLONE").as_deref() == Ok("1");
        for field in ["snapshot_ptr", "text_ptr", "value_ptr"] {
            assert_eq!(original[field] != attempt[field], expect_clone, "{field}");
        }
        assert_eq!(original["text_len"], 256 * 1024 + "recovery-measure:".len());
        assert_eq!(original["value_len"], 64 * 1024);
        assert!(original["text_malloc_size"].as_u64().unwrap() >= original["text_len"].as_u64().unwrap());
        assert!(original["value_malloc_size"].as_u64().unwrap() >= 64 * 1024);
        assert!(attempt["text_malloc_size"].as_u64().unwrap() >= attempt["text_len"].as_u64().unwrap());
        assert!(attempt["value_malloc_size"].as_u64().unwrap() >= attempt["value_len"].as_u64().unwrap());
        let state_at_pause = session.clone_in_memory_history_snapshot().await;
        assert!(state_at_pause.items.len() < original["typed"][0].as_array().unwrap().len());
        if outcome == "future_drop" {
            drop(task);
            // Future drop performs no async restore. Borrowing must not invent one.
            let after = session.clone_in_memory_history_snapshot().await;
            assert_eq!(serde_json::to_value((&after.items, &after.reference_context_item)).unwrap(),
                serde_json::to_value((&state_at_pause.items, &state_at_pause.reference_context_item)).unwrap());
        } else {
            if outcome == "returned_abort" { token.cancel(); }
            probe.release.notify_one();
            if matches!(outcome, "new_input" | "quarantine" | "bounded_retry" | "error") {
                let mut pauses = 1;
                loop {
                tokio::select! {
                    _ = &mut task => break,
                    _ = probe.reached.notified() => {}
                }
                pauses += 1;
                assert!(pauses <= MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES + 1);
                let refreshed = probe.rows.lock().unwrap().clone();
                let newest = &refreshed[refreshed.len() - 2]["selected"]["typed"];
                assert!(*newest == refreshed.last().unwrap()["selected"]["typed"],
                    "refreshed original/attempt typed equality");
                if outcome == "new_input" {
                    assert!(refreshed[0]["selected"]["typed"] != *newest,
                        "accepted new input must refresh original snapshot");
                    assert!(newest[0].as_array().unwrap().iter().any(|item|
                        *item == serde_json::to_value(message("new accepted input".into())).unwrap()));
                } else if quarantine {
                    assert!(refreshed[0]["selected"]["typed"] != *newest,
                        "quarantine must refresh original snapshot");
                    assert!(newest[0].as_array().unwrap().iter().any(|item|
                        item["type"] == "model_context_quarantine"
                        && item["target"]["call_id"] == "recovery-poison"));
                    assert_eq!(rows[1]["trim"], refreshed.last().unwrap()["trim"],
                        "quarantine refresh must retry the same trim plan");
                } else {
                    assert!(refreshed[0]["selected"]["typed"] == *newest,
                        "retry must preserve original snapshot");
                }
                probe.release.notify_one();
                }
                if matches!(outcome, "new_input" | "quarantine" | "bounded_retry") {
                    assert!(pauses >= 2, "must drive a second real recovery");
                }
                if quarantine { assert_eq!(pauses, 2); }
                if outcome == "new_input" {
                    assert_eq!(pauses, 2, "one recovery before and one after admission");
                    // With the fixed large prefix, the completed response with
                    // pending input also triggers one ordinary post-sampling
                    // compact. It uses this shared hook but no suffix snapshot.
                    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), 3);
                } else {
                    assert_eq!(attempts.load(std::sync::atomic::Ordering::SeqCst), pauses);
                }
                if matches!(outcome, "bounded_retry" | "error") {
                    let items = original["typed"][0].as_array().unwrap();
                    let protected_start = items.iter().position(|item|
                        *item == serde_json::to_value(message("current input".into())).unwrap()).unwrap();
                    let plans = (0..MAX_CONTEXT_WINDOW_COMPACT_RECOVERIES).filter(|trim|
                        suffix_trim_plan(items.len(), Some((protected_start, protected_start + 1)), *trim).is_some()
                    ).count();
                    assert_eq!(pauses, plans, "must exhaust exactly the available suffix plans");
                }
            } else {
                task.await;
            }
            let after = session.clone_in_memory_history_snapshot().await;
            if success {
                assert!(after.items.iter().any(|item| item == &message("compacted".into())));
                assert!(after.items.iter().any(|item| item == &message("current input".into())));
            } else {
                assert_eq!(serde_json::to_value((&after.items, &after.reference_context_item, after.compact_window_start)).unwrap(),
                    original["typed"]);
            }
        }
        let mut errors = Vec::new();
        while let Ok(event) = rx.try_recv() {
            if let EventMsg::Error(error) = event.msg { errors.push(error.message); }
        }
        if matches!(outcome, "bounded_retry" | "error") {
            assert_eq!(errors, vec![AUTO_COMPACT_CONTEXT_WINDOW_RECOVERY_FAILED_MESSAGE]);
        } else {
            assert!(errors.is_empty(), "unexpected errors: {errors:?}");
        }
        println!("recovery_matrix outcome={outcome} compact_attempts={} observations={}",
            attempts.load(std::sync::atomic::Ordering::SeqCst), probe.rows.lock().unwrap().len());
        if let Ok(path) = std::env::var("MORPHEUS_RECOVERY_MEASURE_OUT") {
            let mut output = rows;
            // Preserve pointers/capacities, not large duplicated diagnostic DTOs.
            for row in &mut output { row["selected"].as_object_mut().unwrap().remove("typed"); }
            std::fs::write(path, serde_json::to_vec_pretty(&serde_json::json!({
                "outcome": outcome, "expected_clone": expect_clone, "rows": output,
            })).unwrap()).unwrap();
        }
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_success() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("success").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_returned_abort() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("returned_abort").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_future_drop() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("future_drop").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_new_input() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("new_input").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_quarantine() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("quarantine").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_bounded_retry() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("bounded_retry").await;
        });
    }

    #[test]
    #[serial_test::serial(auto_compact_test_hook)]
    fn recovery_snapshot_controlled_error_restore() {
        crate::session::tests::run_with_current_thread_runtime_stack(|| async {
            controlled_case("error").await;
        });
    }
}

pub(super) async fn run_auto_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    #[cfg(test)]
    if let Some(result) = {
        let hook = AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned")
            .clone();
        hook.and_then(|hook| hook(sess.as_ref(), turn_context.as_ref(), reason, phase))
    } {
        let _ = result?;
        return Ok(false);
    }

    run_inline_auto_compact_task(
        Arc::clone(sess),
        Arc::clone(turn_context),
        client_session,
        initial_context_injection,
        reason,
        phase,
        effective_tool_specs,
        cancellation_token.child_token(),
        Arc::clone(model_context_quarantines),
    )
    .await?;
    Ok(false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SuffixTrimPlan {
    /// First item of the prefix that is actually sent to the compact request.
    ///
    /// The retained suffix is appended only *after* the compact succeeds, so it
    /// is not part of this request; advancing `prefix_start` with the trim makes
    /// each recovery attempt's compact payload strictly smaller as a secondary
    /// guarantee. The primary convergence lever is byte-aware suffix trimming
    /// plus gating on true wire bytes, not this field.
    pub(crate) prefix_start: usize,
    pub(crate) prefix_len: usize,
    pub(crate) suffix_end: usize,
    pub(crate) protected_start: usize,
    pub(crate) protected_end: usize,
}

pub(crate) fn suffix_trim_plan(
    total_items: usize,
    protected_range: Option<(usize, usize)>,
    trim_suffix_items: usize,
) -> Option<SuffixTrimPlan> {
    if total_items == 0 {
        return None;
    }

    let (protected_start, protected_end) =
        protected_range.unwrap_or((total_items - 1, total_items));
    if protected_start >= protected_end || protected_end > total_items {
        return None;
    }

    let base_suffix_len = protected_start
        .saturating_sub(1)
        .min(MAX_SUFFIX_STAGED_COMPACT_ATTEMPTS);
    if base_suffix_len < trim_suffix_items {
        return None;
    }

    let retained_suffix_len = base_suffix_len - trim_suffix_items;
    let prefix_len = protected_start - base_suffix_len;
    // Drop the oldest prefix items as the trim deepens. The protected range
    // (current input) lives after the prefix, so it is never dropped.
    let prefix_start = trim_suffix_items.min(prefix_len);
    Some(SuffixTrimPlan {
        prefix_start,
        prefix_len,
        suffix_end: prefix_len + retained_suffix_len,
        protected_start,
        protected_end,
    })
}

/// The `call_id` of a tool-call item, or `None` for non-call items (and for
/// `LocalShellCall`/`ToolSearchCall` without an id, which the normalizer never
/// pairs).
fn response_item_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCall { call_id, .. }
        | ResponseItem::CustomToolCall { call_id, .. } => Some(call_id.as_str()),
        ResponseItem::LocalShellCall {
            call_id: Some(call_id),
            ..
        }
        | ResponseItem::ToolSearchCall {
            call_id: Some(call_id),
            ..
        } => Some(call_id.as_str()),
        _ => None,
    }
}

/// The `call_id` of a tool-output item, or `None` for non-output items.
fn response_item_output_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCallOutput { call_id, .. }
        | ResponseItem::CustomToolCallOutput { call_id, .. } => Some(call_id.as_str()),
        ResponseItem::ToolSearchOutput {
            call_id: Some(call_id),
            ..
        } => Some(call_id.as_str()),
        _ => None,
    }
}

/// Inclusive index ranges `[lo, hi]` of every boundary value that would split a
/// tool call/output pair, merged and sorted.
///
/// A pair whose endpoints sit at `min` and `max` (`min < max`) is split by any
/// boundary `b` with `min < b <= max`, i.e. `b` in `[min + 1, max]`. Interleaved
/// parallel calls (`call_a, call_b, out_a, out_b`) produce overlapping ranges
/// that merge into one, so a single snap moves the boundary clear of every pair
/// it would otherwise cut.
pub(super) fn pair_split_boundaries(items: &[ResponseItem]) -> Vec<(usize, usize)> {
    use std::collections::HashMap;
    // The pairing the normalizer enforces: a `FunctionCallOutput` matches a
    // `FunctionCall` *or* a `LocalShellCall`, and custom/tool-search pairs match
    // themselves. Keying purely by `call_id` reproduces that union.
    //
    // For a (corrupt) history that repeats one `call_id`, track the minimum and
    // maximum index across *every* call and output with that id, so the range
    // spans all occurrences in either order (an output can precede a duplicate
    // call). The `bool` is whether the id was seen as a call and as an output.
    let mut spans: HashMap<&str, (usize, usize, bool, bool)> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        if let Some(call_id) = response_item_call_id(item) {
            let entry = spans.entry(call_id).or_insert((index, index, false, false));
            entry.0 = entry.0.min(index);
            entry.1 = entry.1.max(index);
            entry.2 = true;
        } else if let Some(call_id) = response_item_output_call_id(item) {
            let entry = spans.entry(call_id).or_insert((index, index, false, false));
            entry.0 = entry.0.min(index);
            entry.1 = entry.1.max(index);
            entry.3 = true;
        }
    }

    let mut intervals: Vec<(usize, usize)> = spans
        .iter()
        .filter_map(|(_, &(min, max, saw_call, saw_output))| {
            // Only ids seen as both a call and an output form a pair; a lone
            // call (missing output) or lone output (orphan) needs no range.
            (saw_call && saw_output && min < max).then_some((min + 1, max))
        })
        .collect();
    intervals.sort_unstable();

    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(intervals.len());
    for (lo, hi) in intervals {
        match merged.last_mut() {
            // `lo <= last.hi + 1` merges overlapping and adjacent ranges; an
            // adjacent range has no clean boundary between them anyway.
            Some(last) if lo <= last.1 + 1 => last.1 = last.1.max(hi),
            _ => merged.push((lo, hi)),
        }
    }
    merged
}

/// Largest boundary `<= boundary` that does not split a pair.
fn snap_boundary_down(boundary: usize, split_ranges: &[(usize, usize)]) -> usize {
    for &(lo, hi) in split_ranges {
        if boundary >= lo && boundary <= hi {
            // `lo >= 1`, so `lo - 1` is a valid (and clean) boundary.
            return lo - 1;
        }
    }
    boundary
}

/// Smallest boundary `>= boundary` that does not split a pair.
fn snap_boundary_up(boundary: usize, split_ranges: &[(usize, usize)]) -> usize {
    for &(lo, hi) in split_ranges {
        if boundary >= lo && boundary <= hi {
            return hi + 1;
        }
    }
    boundary
}

fn boundary_splits_pair(boundary: usize, split_ranges: &[(usize, usize)]) -> bool {
    split_ranges
        .iter()
        .any(|&(lo, hi)| boundary >= lo && boundary <= hi)
}

/// Adjust a raw [`suffix_trim_plan`] so none of its three slice boundaries
/// splits a tool call from its output.
///
/// The compact-recovery slice is `prefix = items[prefix_start..prefix_len]`,
/// `suffix = items[prefix_len..suffix_end] + items[protected_start..protected_end]`,
/// and everything else is dropped. Each boundary can cut a pair:
///
/// * `prefix_len` — the call lands in the sampled prefix with its output in the
///   retained suffix, so `for_prompt` reports a missing output (the chronic
///   `Custom tool call output is missing` error).
/// * `suffix_end` — the call is retained but its output falls in the dropped
///   gap, so the next turn's prompt sees an orphan call.
/// * `prefix_start` — the call is dropped but its output is retained, so the
///   prompt sees an orphan output.
///
/// The snaps keep real data instead of fabricating or dropping it:
/// `suffix_end` expands up to retain a trailing output, and `prefix_start` /
/// `prefix_len` shrink down so the pair stays whole in the retained suffix (the
/// smaller sampled prefix is also what recovery wants). The protected current
/// input is a single message and never straddles a pair, so `suffix_end` stays
/// `<= protected_start`.
pub(crate) fn snap_suffix_trim_plan_to_pairs(
    items: &[ResponseItem],
    plan: SuffixTrimPlan,
) -> SuffixTrimPlan {
    debug_assert!(
        plan.protected_end <= items.len(),
        "plan protected range {}..{} out of bounds for {} items",
        plan.protected_start,
        plan.protected_end,
        items.len(),
    );
    let split_ranges = pair_split_boundaries(items);
    snap_suffix_trim_plan_to_pairs_with_ranges(plan, &split_ranges)
}

/// The pure snapping step, taking precomputed [`pair_split_boundaries`].
///
/// Split out so the byte-budget scan can compute the ranges once and snap each
/// candidate plan without re-walking the history per step.
fn snap_suffix_trim_plan_to_pairs_with_ranges(
    mut plan: SuffixTrimPlan,
    split_ranges: &[(usize, usize)],
) -> SuffixTrimPlan {
    if split_ranges.is_empty() {
        return plan;
    }

    // 1. `suffix_end`: retain a trailing output rather than dropping it. If
    //    expanding to the output would cross into the protected current input,
    //    drop the whole pair instead so the boundary is still clean.
    let expanded_end = snap_boundary_up(plan.suffix_end, split_ranges);
    plan.suffix_end = if expanded_end <= plan.protected_start {
        expanded_end
    } else {
        snap_boundary_down(plan.suffix_end, split_ranges)
    };

    // 2. `prefix_len`: move a call that would be sampled without its output out
    //    of the compacted prefix and into the retained suffix.
    plan.prefix_len = snap_boundary_down(plan.prefix_len, split_ranges);

    // 3. `prefix_start`: keep the whole pair instead of dropping the call while
    //    retaining its output. Snap after clamping to `prefix_len` so the final
    //    value is clean even when the clamp moved it.
    plan.prefix_start = snap_boundary_down(plan.prefix_start.min(plan.prefix_len), split_ranges);

    // 4. Restore ordering; `prefix_len` is already clean, so raising
    //    `suffix_end` to it stays clean.
    plan.suffix_end = plan.suffix_end.max(plan.prefix_len);
    debug_assert!(
        !boundary_splits_pair(plan.prefix_start, split_ranges)
            && !boundary_splits_pair(plan.prefix_len, split_ranges)
            && !boundary_splits_pair(plan.suffix_end, split_ranges),
        "snapped plan still splits a pair: {plan:?} ranges={split_ranges:?}"
    );
    plan
}

/// Whether the last prefix item is a tool call whose output begins the suffix.
///
/// Used only as a debug invariant at the recovery slice seam.
fn prefix_ends_with_split_call(prefix: &[ResponseItem], suffix: &[ResponseItem]) -> bool {
    let Some(call_id) = prefix.last().and_then(response_item_call_id) else {
        return false;
    };
    let Some(output_call_id) = suffix.first().and_then(response_item_output_call_id) else {
        return false;
    };
    // A `FunctionCallOutput` may pair with a `LocalShellCall` as well as a
    // `FunctionCall`, so compare by `call_id` only, matching the normalizer.
    call_id == output_call_id
}

/// Choose how many suffix items the next recovery attempt should trim.
///
/// `min_trim` is the monotonic floor the caller advances past the previously
/// used plan; without a byte limit this returns it unchanged, preserving the
/// legacy one-item-per-attempt progression. With a byte limit it searches the
/// smallest trim whose *whole* next body (prefix after `prefix_start` plus the
/// retained suffix plus the protected current input) fits half the limit, so a
/// real overflow converges within a turn instead of walking the suffix one item
/// at a time. The result is never smaller than `min_trim`, so repeated failures
/// against an unchanged snapshot still make strict progress.
pub(crate) fn recovery_trim_for_byte_budget(
    history: &crate::state::InMemoryHistorySnapshot,
    protected_range: Option<(usize, usize)>,
    min_trim: usize,
    byte_limit: Option<i64>,
) -> usize {
    let Some(limit) = byte_limit.filter(|limit| *limit > 0) else {
        // No byte limit: preserve the legacy one-item-per-attempt progression.
        return min_trim;
    };
    let total_items = history.items.len();
    let Some(base) = suffix_trim_plan(total_items, protected_range, 0) else {
        return min_trim;
    };
    // Leave headroom for the compact summary and the fresh initial context that
    // are re-added to the retained suffix after a successful compaction.
    let target = limit / 2;
    // The sent body is `items[prefix_start..prefix_len]` + the retained suffix
    // + the protected range. As the trim deepens, `prefix_start` advances and
    // `suffix_end` retreats together, so scan the trim value that first fits.
    // A prefix sum of wire bytes keeps each candidate O(1) instead of
    // re-serializing the whole body per step.
    // Inline images are compressed when the prompt is projected, so measure the
    // compressed form here too; otherwise a screenshot-heavy history would be
    // trimmed as if it still carried the original multi-megabyte payloads.
    let mut wire_items = history.items.clone();
    context_manager::compress_inline_images(&mut wire_items);
    let mut wire_prefix_sum = Vec::with_capacity(total_items + 1);
    wire_prefix_sum.push(0i64);
    for item in &wire_items {
        let next = wire_prefix_sum
            .last()
            .copied()
            .unwrap_or(0)
            .saturating_add(context_manager::estimate_response_item_wire_bytes(item));
        wire_prefix_sum.push(next);
    }
    let range_bytes = |start: usize, end: usize| -> i64 {
        wire_prefix_sum[end].saturating_sub(wire_prefix_sum[start])
    };
    let base_suffix_len = base.suffix_end.saturating_sub(base.prefix_len);
    // Snapping to pair edges only ever *expands* the sent range (prefix_start
    // moves down, suffix_end moves up), so estimate the bytes of the *snapped*
    // plan — the same plan the slice will actually send — not the raw one.
    let split_ranges = pair_split_boundaries(&history.items);
    let mut best = None;
    for trim in min_trim..=base_suffix_len {
        let Some(plan) = suffix_trim_plan(total_items, protected_range, trim) else {
            break;
        };
        let plan = snap_suffix_trim_plan_to_pairs_with_ranges(plan, &split_ranges);
        // `[prefix_start..suffix_end]` covers the prefix and retained suffix;
        // the protected range follows it.
        let sent_bytes = range_bytes(plan.prefix_start, plan.suffix_end)
            .saturating_add(range_bytes(plan.protected_start, plan.protected_end));
        best = Some(trim);
        if sent_bytes <= target {
            break;
        }
    }
    best.unwrap_or(min_trim)
}

async fn run_auto_compact_with_retained_suffix(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    initial_context_injection: InitialContextInjection,
    reason: CompactionReason,
    phase: CompactionPhase,
    retained_suffix: Vec<ResponseItem>,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    #[cfg(test)]
    if let Some(result) = {
        let hook = AUTO_COMPACT_TEST_HOOK
            .lock()
            .expect("auto compact test hook mutex poisoned")
            .clone();
        hook.and_then(|hook| hook(sess.as_ref(), turn_context.as_ref(), reason, phase))
    } {
        let _ = result?;
        if !retained_suffix.is_empty() {
            let mut items = sess.clone_history().await.raw_items().to_vec();
            items.extend(retained_suffix);
            sess.replace_in_memory_history_for_compact_prefix(items)
                .await;
        }
        return Ok(false);
    }

    run_inline_auto_compact_task_with_retained_suffix(
        Arc::clone(sess),
        Arc::clone(turn_context),
        client_session,
        initial_context_injection,
        reason,
        phase,
        retained_suffix,
        effective_tool_specs,
        cancellation_token.child_token(),
        Some(Arc::clone(model_context_quarantines)),
        /*emit_context_window_error*/ false,
    )
    .await?;
    Ok(false)
}

/// Measure the bytes a suffix-trimmed compact attempt actually sends.
///
/// The measurement serializes both bodies in full, so it must only run when the
/// provider-phase diagnostic is on. Returning `None` (without calling `measure`)
/// when the gate is off keeps the `serde_json::to_vec` walk from ever running.
fn suffix_trimmed_sent_bytes(measure: impl FnOnce() -> usize) -> Option<usize> {
    if model_service::ProviderPhase::enabled() {
        Some(measure())
    } else {
        None
    }
}

pub(super) async fn run_suffix_trimmed_context_limit_compact(
    sess: &Arc<Session>,
    turn_context: &Arc<TurnContext>,
    client_session: &mut dyn model_service_api::ModelTurnClientApi,
    original_history: &InMemoryHistorySnapshot,
    protected_range: Option<(usize, usize)>,
    trim_suffix_items: usize,
    effective_tool_specs: Option<&[tool_service_api::ToolSpec]>,
    cancellation_token: &CancellationToken,
    model_context_quarantines: &ModelContextQuarantineState,
) -> ProtocolResult<bool> {
    let total_items = original_history.items.len();
    let Some(plan) = suffix_trim_plan(total_items, protected_range, trim_suffix_items) else {
        return Err(ProtocolErr::ContextWindowExceeded);
    };
    // The plan is pure index math and can land a boundary between a tool call
    // and its output. Snap the boundaries to pair edges so the sampled prefix
    // never carries an orphan call (which `for_prompt` would turn into a
    // synthetic "aborted" output) and the retained suffix never carries an
    // orphan call/output.
    let plan = snap_suffix_trim_plan_to_pairs(&original_history.items, plan);

    trace_context_window_recovery(sess, turn_context, trim_suffix_items).await;

    // Only the prefix is sampled by the compact request. Advancing
    // `prefix_start` with the trim is what makes each retry send strictly less
    // history; the retained suffix is appended after a successful compact.
    let mut prefix = original_history.items[plan.prefix_start..plan.prefix_len].to_vec();
    let mut suffix = original_history.items[plan.prefix_len..plan.suffix_end].to_vec();
    suffix.extend(
        original_history.items[plan.protected_start..plan.protected_end]
            .iter()
            .cloned(),
    );
    // The snapped plan must not hand the compact request a prefix whose final
    // item is a tool call whose output lives in the retained suffix: that is
    // exactly the split `for_prompt` turns into a synthetic "aborted" output.
    debug_assert!(
        !prefix_ends_with_split_call(&prefix, &suffix),
        "snapped recovery prefix ends mid-pair: prefix_len={} suffix_end={}",
        plan.prefix_len,
        plan.suffix_end,
    );
    // Diagnostic-only: a real recovery loop ran 17 times without the sent
    // request shrinking, so record what each attempt actually sends.
    let sent_items = prefix.len() + suffix.len();
    // Serializing prefix+suffix is a full walk of both bodies; the helper only
    // runs it when the provider-phase diagnostic is on. `sent_items` above is
    // just a length sum, so it stays outside the gate.
    if let Some(sent_bytes) = suffix_trimmed_sent_bytes(|| {
        serde_json::to_vec(&prefix).map(|b| b.len()).unwrap_or(0)
            + serde_json::to_vec(&suffix).map(|b| b.len()).unwrap_or(0)
    }) {
        tracing::info!(
            target: "app_server.performance",
            event = "context_window_recovery_attempt",
            thread_id = %sess.thread_id(),
            turn_id = %turn_context.sub_id,
            trim_suffix_items,
            total_items = total_items,
            prefix_start = plan.prefix_start,
            prefix_len = plan.prefix_len,
            retained_suffix_len = plan.suffix_end.saturating_sub(plan.prefix_len),
            protected_start = plan.protected_start,
            protected_end = plan.protected_end,
            sent_items,
            sent_bytes,
            "context-window compact recovery attempt"
        );
    }
    context_manager::preserve_relevant_model_context_quarantines(
        &original_history.items,
        &mut prefix,
    );
    context_manager::preserve_relevant_model_context_quarantines(
        &original_history.items,
        &mut suffix,
    );
    sess.replace_in_memory_history_for_compact_prefix(prefix)
        .await;

    #[cfg(all(test, target_os = "macos"))]
    recovery_snapshot_tests::pause_attempt(original_history, trim_suffix_items).await;

    match run_auto_compact_with_retained_suffix(
        sess,
        turn_context,
        client_session,
        InitialContextInjection::BeforeLastUserMessage,
        CompactionReason::ContextLimit,
        CompactionPhase::MidTurn,
        suffix,
        effective_tool_specs,
        cancellation_token,
        model_context_quarantines,
    )
    .await
    {
        Ok(reset_client_session) => Ok(reset_client_session),
        Err(err) => {
            sess.restore_in_memory_history_snapshot(original_history.clone())
                .await;
            Err(err)
        }
    }
}
