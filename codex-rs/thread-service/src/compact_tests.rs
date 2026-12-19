use super::*;
use pretty_assertions::assert_eq;
use protocol::error::ProtocolErr;
use protocol::error::InvalidModelInputError;
use protocol::error::ModelInputItemKind;
use protocol::error::ModelInputItemReference;
use protocol::models::ContentItem;
use protocol::protocol::Event;
use protocol::protocol::RolloutItem;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

#[test]
fn compact_follow_up_uses_latest_canonical_assistant_message() {
    let mut latest = None;

    update_latest_compact_canonical(&mut latest, Some("first summary".to_string()));
    update_latest_compact_canonical(&mut latest, None);
    update_latest_compact_canonical(&mut latest, Some("final summary".to_string()));

    assert_eq!(latest.as_deref(), Some("final summary"));
}

const CONTAMINATED_COMPACT_SUMMARY: &str = "<｜｜DSML｜｜ calls>\n<｜｜DSML｜｜ invoke name=\"exec_command\">\n<｜｜DSML｜｜ parameter name=\"cmd\" string=\"true\">cd ~ && git status --short</｜｜DSML｜｜ parameter>\n</｜｜DSML｜｜ invoke>";

#[test]
fn compact_summary_rejects_full_width_tool_markers() {
    assert!(!compact_summary_is_usable(CONTAMINATED_COMPACT_SUMMARY));
}

#[test]
fn compact_summary_rejects_ascii_special_token_markers() {
    assert!(!compact_summary_is_usable(
        "## Current Goal\n<|tool_call|>exec_command<|/tool_call|>"
    ));
    assert!(!compact_summary_is_usable("<|endoftext|>"));
    assert!(!compact_summary_is_usable("<|im_start|>system"));
}

#[test]
fn compact_summary_rejects_standalone_closing_tool_token() {
    assert!(!compact_summary_is_usable("<|/tool_call|>"));
}

#[test]
fn compact_summary_rejects_token_after_unclosed_marker() {
    assert!(!compact_summary_is_usable(
        "literal <| text and <|tool_call|>"
    ));
}

#[test]
fn compact_summary_accepts_normal_section_summary() {
    let text = "## Current Goal\nShip the compact guard.\n\n## Next Steps\nAdd focused tests.";

    assert!(compact_summary_is_usable(text));
}

#[test]
fn compact_summary_accepts_custom_section_names() {
    let text = "## 我的结构\n保留自定义 compact prompt 的输出。\n\n## 后续\n无需固定 section 名。";

    assert!(compact_summary_is_usable(text));
}

#[test]
fn compact_summary_accepts_normal_technical_text() {
    for text in [
        "Generic code: `Vec<T>` and `a<b`.",
        "| Step | Owner |\n| --- | --- |\n| Guard | compact |",
        "```text\nleft | right\n```",
        "The bound is `a <|b|>`.",
        "Open marker without a token: `<|` and a later `|>`.",
        "Comparison: `x <|y` and `z|>` separately.",
    ] {
        assert!(compact_summary_is_usable(text), "{text}");
    }
}

#[test]
fn compact_summary_rejects_blank_text() {
    assert!(!compact_summary_is_usable(""));
    assert!(!compact_summary_is_usable(" \n\t "));
}

#[test]
fn compact_summary_stream_guard_holds_split_markers_and_whitespace() {
    let mut guard = CompactSummaryStreamGuard::default();
    let mut emitted = String::new();
    emitted.push_str(&guard.push("## Goal\n"));
    emitted.push_str(&guard.push(" "));
    assert!(!guard.is_suppressed(), "plain whitespace must not suppress");
    for chunk in ["<", "｜", "｜", "D", "S", "M", "L", "｜", "｜", " ", "calls>"] {
        emitted.push_str(&guard.push(chunk));
    }
    assert!(!emitted.contains("<｜｜"), "emitted text: {emitted}");
    assert!(guard.is_suppressed());
    assert_eq!(guard.flush_pending(), "");
}

#[test]
fn compact_summary_stream_guard_releases_non_token_marker() {
    let mut guard = CompactSummaryStreamGuard::default();
    let emitted = guard.push("literal <| text");

    assert_eq!(emitted, "literal <| text");
    assert!(!guard.is_suppressed());
}

#[test]
fn compact_summary_stream_guard_holds_bytewise_ascii_tool_tokens() {
    for token in ["<|tool_call|>", "<|/tool_call|>", "<|//tool_call|>"] {
        let mut guard = CompactSummaryStreamGuard::default();
        let mut emitted = String::new();
        for character in token.chars() {
            emitted.push_str(&guard.push(&character.to_string()));
        }

        assert!(
            !emitted.contains("<|tool")
                && !emitted.contains("<|/tool")
                && !emitted.contains("<|//tool"),
            "leaked from {token}: {emitted}"
        );
        assert!(guard.is_suppressed(), "{token}");
        assert_eq!(guard.flush_pending(), "", "{token}");
    }
}

use std::borrow::Borrow;

fn take_remaining(counter: &std::sync::atomic::AtomicUsize) -> bool {
    let mut current = counter.load(Ordering::SeqCst);
    while current > 0 {
        match counter.compare_exchange(
            current,
            current - 1,
            Ordering::SeqCst,
            Ordering::SeqCst,
        ) {
            Ok(_) => return true,
            Err(actual) => current = actual,
        }
    }
    false
}

fn assert_no_contaminated_agent_message<T: Borrow<RolloutItem>>(items: &[T]) {
    for item in items {
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item.borrow()
            && let TurnItem::AgentMessage(message) = &event.item
        {
            for content in &message.content {
                let protocol::items::AgentMessageContent::Text { text } = content;
                assert!(
                    !text.contains("<｜｜") && !text.contains("<|tool"),
                    "contaminated agent message was displayed: {text}"
                );
            }
        }
    }
}

fn assert_no_contaminated_summary_delta<T: Borrow<RolloutItem>>(items: &[T]) {
    for item in items {
        if let RolloutItem::EventMsg(EventMsg::AgentMessageContentDelta(event)) = item.borrow()
            && !compact_summary_is_usable(&event.delta)
        {
            assert!(
                !event.delta.contains("<｜｜") && !event.delta.contains("<|"),
                "contaminated summary delta was displayed: {}",
                event.delta
            );
        }
    }
}

/// Asserts that no `AgentMessage` item was projected for the compact summary.
fn assert_no_projected_compact_summary<T: Borrow<RolloutItem>>(
    items: &[T],
    summary_display_id: &str,
) {
    for item in items {
        if let RolloutItem::EventMsg(
            EventMsg::ItemStarted(protocol::protocol::ItemStartedEvent { item, .. })
            | EventMsg::ItemCompleted(protocol::protocol::ItemCompletedEvent { item, .. }),
        ) = item.borrow()
        {
            assert!(
                !matches!(item, TurnItem::AgentMessage(message) if message.id == summary_display_id),
                "compact summary must not be projected as an agent message"
            );
        }
    }
}

fn compact_summary_display_id_from_snapshot<T: Borrow<RolloutItem>>(items: &[T]) -> String {
    items
        .iter()
        .rev()
        .find_map(|item| match item.borrow() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
                TurnItem::ContextCompaction(compaction) => {
                    Some(format!("{}:summary", compaction.id))
                }
                _ => None,
            },
            _ => None,
        })
        .expect("compact snapshot should contain a completed compaction marker")
}

struct CompactFallbackTurnClient {
    request_count: Arc<AtomicUsize>,
    http_request_count: Arc<AtomicUsize>,
    fallback_activations: Arc<AtomicUsize>,
    http_fallback_active: bool,
    http_failures_remaining: Arc<AtomicUsize>,
    invalid_model_input: bool,
    permanent_error: Option<ProtocolErr>,
    always_retryable_error: bool,
    always_switch_transport: bool,
    implicit_fallback_on_first_request: bool,
    compact_summary: Option<String>,
    /// When set, each compact request consumes the next summary by request
    /// index, so a retry can return a different result than the first attempt.
    compact_summaries: Option<Vec<String>>,
    /// Counts how many responses actually served a compact summary. Unlike
    /// `request_count` this is unaffected by transport/retry bookkeeping, so it
    /// directly measures the number of compact sampling attempts.
    summary_served_count: Arc<AtomicUsize>,
    stream_compact_summary: bool,
    /// When set, `stream_responses` never resolves, standing in for an isolated
    /// sampling request stuck inside a long HTTP retry backoff.
    pending_stream: bool,
}

impl model_service_api::ModelTurnClientApi for CompactFallbackTurnClient {
    fn provider(&self) -> Option<&str> {
        None
    }

    fn replace_prepared_request(
        &mut self,
        _prepared_request: model_service_api::PreparedModelProviderRequest,
    ) -> bool {
        true
    }

    fn begin_request_transport(&mut self) {
        self.http_fallback_active = false;
    }

    fn fallback_transport_active(&self) -> bool {
        self.http_fallback_active
    }

    fn reset_websocket_session(&mut self) {}

    fn send_response_processed<'a>(
        &'a self,
        _response_id: &'a str,
    ) -> model_service_api::ModelFuture<'a, ()> {
        Box::pin(async {})
    }

    fn prewarm_websocket(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<'_, Result<(), model_service_api::ModelRequestError>> {
        Box::pin(async { Ok(()) })
    }

    fn stream_responses(
        &mut self,
        _request: model_service_api::TurnModelRequest,
    ) -> model_service_api::ModelFuture<
        '_,
        Result<model_service_api::ModelResponseStream, model_service_api::ModelRequestError>,
    > {
        let request_index = self.request_count.fetch_add(1, Ordering::SeqCst);
        if self.implicit_fallback_on_first_request && !self.http_fallback_active {
            self.http_fallback_active = true;
        }
        let http_fallback_active = self.http_fallback_active;
        let http_failures_remaining = Arc::clone(&self.http_failures_remaining);
        let invalid_model_input = self.invalid_model_input;
        let permanent_error = self.permanent_error.take();
        let always_retryable_error = self.always_retryable_error;
        let http_request_count = Arc::clone(&self.http_request_count);
        let compact_summary = self
            .compact_summaries
            .as_ref()
            .and_then(|summaries| summaries.get(request_index).cloned())
            .or_else(|| self.compact_summary.clone());
        let summary_served_count = Arc::clone(&self.summary_served_count);
        let stream_compact_summary = self.stream_compact_summary;
        let pending_stream = self.pending_stream;
        Box::pin(async move {
            if pending_stream {
                std::future::pending::<()>().await;
            }
            if always_retryable_error {
                return Err(model_service_api::ModelRequestError::from_codex_err(
                    ProtocolErr::Stream("stream disconnected".to_string(), None),
                ));
            }
            if let Some(error) = permanent_error {
                return Err(model_service_api::ModelRequestError::from_codex_err(
                    error,
                ));
            }
            if invalid_model_input {
                return Err(model_service_api::ModelRequestError::from_codex_err(
                    ProtocolErr::InvalidModelInput(InvalidModelInputError {
                        message: "invalid compact input".to_string(),
                        error_type: Some("invalid_request_error".to_string()),
                        code: Some("invalid_value".to_string()),
                        param: Some("input[0].arguments".to_string()),
                        input_index: Some(0),
                        source: None,
                    }),
                ));
            }
            if !http_fallback_active {
                return Err(model_service_api::ModelRequestError::new(
                    "websocket disconnected",
                ));
            }
            http_request_count.fetch_add(1, Ordering::SeqCst);
            if take_remaining(&http_failures_remaining)
            {
                return Err(model_service_api::ModelRequestError::new(
                    "http disconnected",
                ));
            }
            let mut events = Vec::new();
            if let Some(summary) = compact_summary {
                summary_served_count.fetch_add(1, Ordering::SeqCst);
                let item = ResponseItem::Message {
                    id: Some("compact-summary".to_string()),
                    role: "assistant".to_string(),
                    content: vec![ContentItem::OutputText {
                        text: if stream_compact_summary {
                            String::new()
                        } else {
                            summary.clone()
                        },
                    }],
                    phase: None,
                };
                events.push(model_service_api::ModelResponseEvent::ItemAdded { item });
                if stream_compact_summary {
                    for delta in summary.chars() {
                        events.push(model_service_api::ModelResponseEvent::OutputTextDelta {
                            delta: delta.to_string(),
                        });
                    }
                } else {
                    events.push(model_service_api::ModelResponseEvent::ItemDone {
                        item: ResponseItem::Message {
                            id: Some("compact-summary".to_string()),
                            role: "assistant".to_string(),
                            content: vec![ContentItem::OutputText { text: summary }],
                            phase: None,
                        },
                    });
                }
            }
            events.push(model_service_api::ModelResponseEvent::Completed {
                response_id: "compact-response".to_string(),
                source_usage: Default::default(),
                token_usage: None,
                end_turn: Some(true),
            });
            let events = events
                .into_iter()
                .map(Ok::<_, model_service_api::ModelRequestError>);
            Ok(Box::pin(futures::stream::iter(events))
                as model_service_api::ModelResponseStream)
        })
    }

    fn try_switch_fallback_transport(
        &mut self,
        _session_telemetry: session_telemetry_api::SharedSessionTelemetry,
        _model_info: protocol::openai_models::ModelInfo,
    ) -> bool {
        if self.always_switch_transport {
            self.fallback_activations.fetch_add(1, Ordering::SeqCst);
            return true;
        }
        if self.http_fallback_active {
            return false;
        }
        self.http_fallback_active = true;
        self.fallback_activations.fetch_add(1, Ordering::SeqCst);
        true
    }
}

#[derive(Default)]
struct VisibleCompactFailures {
    errors: Vec<String>,
    warnings: Vec<String>,
    stream_errors: Vec<String>,
    retracted_item_ids: Vec<Vec<String>>,
}

fn drain_visible_compact_failures(rx: &async_channel::Receiver<Event>) -> VisibleCompactFailures {
    let mut failures = VisibleCompactFailures::default();
    while let Ok(event) = rx.try_recv() {
        match event.msg {
            EventMsg::Error(error) => failures.errors.push(error.message),
            EventMsg::Warning(warning) => failures.warnings.push(warning.message),
            EventMsg::StreamError(error) => failures.stream_errors.push(error.message),
            EventMsg::ItemRetracted(retraction) => {
                failures.retracted_item_ids.push(retraction.item_ids);
            }
            _ => {}
        }
    }
    failures
}

fn assert_single_compaction_retraction(failures: &VisibleCompactFailures) {
    assert_eq!(failures.retracted_item_ids.len(), 1);
    assert_eq!(failures.retracted_item_ids[0].len(), 2);
    assert_eq!(
        failures.retracted_item_ids[0][1],
        format!("{}:summary", failures.retracted_item_ids[0][0])
    );
}

fn compact_fallback_client(
    http_failures: usize,
    invalid_model_input: bool,
) -> (
    CompactFallbackTurnClient,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
    Arc<AtomicUsize>,
) {
    let request_count = Arc::new(AtomicUsize::new(0));
    let http_request_count = Arc::new(AtomicUsize::new(0));
    let fallback_activations = Arc::new(AtomicUsize::new(0));
    (
        CompactFallbackTurnClient {
            request_count: Arc::clone(&request_count),
            http_request_count: Arc::clone(&http_request_count),
            fallback_activations: Arc::clone(&fallback_activations),
            // Simulate a prior request that used HTTP; compact must start a fresh WS phase.
            http_fallback_active: true,
            http_failures_remaining: Arc::new(AtomicUsize::new(http_failures)),
            invalid_model_input,
            permanent_error: None,
            always_retryable_error: false,
            always_switch_transport: false,
            implicit_fallback_on_first_request: false,
            compact_summary: None,
            compact_summaries: None,
            summary_served_count: Arc::new(AtomicUsize::new(0)),
            stream_compact_summary: false,
            pending_stream: false,
        },
        request_count,
        http_request_count,
        fallback_activations,
    )
}

async fn process_compacted_history_with_test_session(
    compacted_history: Vec<ResponseItem>,
    previous_turn_settings: Option<&PreviousTurnSettings>,
) -> (Vec<ResponseItem>, Vec<ResponseItem>) {
    let (session, turn_context) = crate::session::tests::make_session_and_context().await;
    session
        .set_previous_turn_settings(previous_turn_settings.cloned())
        .await;
    let initial_context = session.build_initial_context(&turn_context).await;
    let refreshed = crate::compact::process_compacted_history(
        &session,
        &turn_context,
        compacted_history,
        InitialContextInjection::BeforeLastUserMessage,
    )
    .await;
    (refreshed, initial_context)
}

fn user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

fn assistant_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "assistant".to_string(),
        content: vec![ContentItem::OutputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

async fn run_test_compact(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    trigger: CompactionTrigger,
    retained_suffix: Vec<ResponseItem>,
    client: CompactFallbackTurnClient,
) -> ProtocolResult<String> {
    run_test_compact_with_cancellation(
        session,
        turn_context,
        trigger,
        retained_suffix,
        client,
        tokio_util::sync::CancellationToken::new(),
    )
    .await
}

async fn run_test_compact_with_cancellation(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    trigger: CompactionTrigger,
    retained_suffix: Vec<ResponseItem>,
    mut client: CompactFallbackTurnClient,
    cancellation_token: tokio_util::sync::CancellationToken,
) -> ProtocolResult<String> {
    run_compact_task_with_identity(
        session,
        turn_context,
        &mut client,
        Vec::new(),
        InitialContextInjection::BeforeLastUserMessage,
        trigger,
        retained_suffix,
        Some(&[]),
        cancellation_token,
        /*emit_context_window_error*/ true,
        Some(Arc::new(tokio::sync::Mutex::new(
            std::collections::HashSet::new(),
        ))),
    )
    .await
}

async fn run_test_compact_without_tool_capture(
    session: Arc<Session>,
    turn_context: Arc<TurnContext>,
    mut client: CompactFallbackTurnClient,
) -> ProtocolResult<String> {
    run_compact_task_with_identity(
        session,
        turn_context,
        &mut client,
        Vec::new(),
        InitialContextInjection::BeforeLastUserMessage,
        CompactionTrigger::Manual,
        Vec::new(),
        None,
        tokio_util::sync::CancellationToken::new(),
        /*emit_context_window_error*/ true,
        Some(Arc::new(tokio::sync::Mutex::new(
            std::collections::HashSet::new(),
        ))),
    )
    .await
}

async fn compact_test_session_with_rx() -> (
    Arc<Session>,
    Arc<TurnContext>,
    async_channel::Receiver<protocol::protocol::Event>,
) {
    let (session, turn_context, rx) =
        crate::session::tests::make_session_and_context_with_rx().await;
    let mut session = Arc::into_inner(session).expect("test session should have one owner");
    let mut turn_context =
        Arc::into_inner(turn_context).expect("test turn context should have one owner");
    let config = session.get_config().await;
    let thread_store: Arc<dyn thread_store_api::ThreadStore> =
        Arc::new(thread_store::InMemoryThreadStore::default());
    let live_thread = thread_store::LiveThread::create(
        Arc::clone(&thread_store),
        thread_store_api::CreateThreadParams {
            thread_id: session.conversation_id,
            forked_from_id: None,
            source: protocol::protocol::SessionSource::Exec,
            thread_source: None,
            base_instructions: protocol::models::BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: thread_store_api::ThreadPersistenceMetadata {
                cwd: Some(config.cwd.to_path_buf()),
                model_provider: config.model_provider_id.clone(),
                memory_mode: protocol::protocol::ThreadMemoryMode::Disabled,
                root_agent_role: None,
                root_agent_role_description: None,
                root_agent_role_instructions: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: thread_store_api::ThreadEventPersistenceMode::Limited,
        },
    )
    .await
    .expect("create compact test persistence");
    session.services.thread_store = thread_store;
    session.services.live_thread = Some(Arc::new(live_thread));
    let session = Arc::new(session);
    turn_context.session = Arc::downgrade(&session);
    // Production always records the initial context (and thus the reference
    // context item) during session init before any turn or compact runs. This
    // fixture builds a session without that init path, so mirror it here;
    // otherwise the prepared-tools audit has no stable display identity to
    // persist and the compact dispatch fails closed.
    session
        .record_initial_context_and_set_reference_context_item(&turn_context)
        .await;
    (session, Arc::new(turn_context), rx)
}

#[tokio::test(start_paused = true)]
async fn compact_hidden_http_fallback_failure_retries_http_until_success() {
    for (trigger, retained_suffix) in [
        (CompactionTrigger::Manual, Vec::new()),
        (
            CompactionTrigger::Auto,
            vec![user_message("protected current request")],
        ),
    ] {
        let (session, turn_context, rx) = compact_test_session_with_rx().await;
        let (mut client, request_count, http_request_count, fallback_activations) =
            compact_fallback_client(/*http_failures*/ 1, /*invalid_model_input*/ false);
        client.implicit_fallback_on_first_request = true;

        let result = run_test_compact(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            trigger,
            retained_suffix,
            client,
        )
        .await;

        assert!(result.is_ok());
        assert_eq!(request_count.load(Ordering::SeqCst), 2);
        assert_eq!(http_request_count.load(Ordering::SeqCst), 2);
        assert_eq!(fallback_activations.load(Ordering::SeqCst), 0);
        let failures = drain_visible_compact_failures(&rx);
        assert!(failures.errors.is_empty());
        assert_eq!(failures.warnings.len(), 1);
        assert!(failures.warnings[0].contains("Long threads and multiple compactions"));
        assert!(failures.stream_errors.is_empty());
        assert!(failures.retracted_item_ids.is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn ordinary_compact_retries_websocket_once_then_uses_http() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(Ordering::SeqCst), 3);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 1);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 1);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(failures.warnings.len(), 1);
    assert!(failures.warnings[0].contains("Long threads and multiple compactions"));
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test(start_paused = true)]
async fn ordinary_compact_succeeds_when_tool_capture_is_unavailable() {
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let (client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);

    let result =
        run_test_compact_without_tool_capture(Arc::clone(&session), turn_context, client).await;

    assert!(result.is_ok());
    assert!(
        session
            .live_display_snapshot()
            .await
            .items
            .iter()
            .all(|item| {
                !matches!(
                    item.as_ref(),
                    RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                        if matches!(
                            &event.item,
                            TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                                kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                                ..
                            })
                        )
                )
            })
    );
}

#[tokio::test(start_paused = true)]
async fn compact_falls_back_when_sampled_summary_contains_tool_markers() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.compact_summary = Some(CONTAMINATED_COMPACT_SUMMARY.to_string());

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
    )
    .await
    .expect("compact should fall back instead of failing");

    assert_eq!(result, DEFAULT_COMPACTED_MESSAGE);
    let snapshot = session.live_display_snapshot().await;
    let display_summary = snapshot.items.iter().rev().find_map(|item| match item.as_ref() {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::ContextCompaction(compaction) => compaction.summary.clone(),
            _ => None,
        },
        _ => None,
    });
    // The placeholder is no longer exposed as a summary on the marker.
    assert_eq!(display_summary, None);
    assert_no_contaminated_agent_message(&snapshot.items);
    assert_no_contaminated_summary_delta(&snapshot.items);
    let summary_display_id = compact_summary_display_id_from_snapshot(&snapshot.items);
    assert_no_projected_compact_summary(&snapshot.items, &summary_display_id);

    let history = session
        .live_thread()
        .expect("compact test session should be durable")
        .load_history(/*include_archived*/ false)
        .await
        .expect("load durable compact history");
    let durable_compacted = history.items.iter().rev().find_map(|item| match item {
        RolloutItem::Compacted(compacted) => Some(compacted),
        _ => None,
    });
    assert_eq!(
        durable_compacted.map(|compacted| compacted.message.as_str()),
        Some(DEFAULT_COMPACTED_MESSAGE)
    );
    assert_no_contaminated_agent_message(&history.items);

    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(
        count_warnings_containing(&failures, "usable summary"),
        1,
        "a retried-but-still-unusable summary should warn exactly once: {:?}",
        failures.warnings
    );
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test(start_paused = true)]
async fn isolated_compact_falls_back_when_summary_contains_tool_markers() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.compact_summary = Some(CONTAMINATED_COMPACT_SUMMARY.to_string());

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await
    .expect("staged compact should fall back instead of failing");

    assert_eq!(result, DEFAULT_COMPACTED_MESSAGE);
    let snapshot = session.live_display_snapshot().await;
    assert_no_contaminated_agent_message(&snapshot.items);
    assert_no_contaminated_summary_delta(&snapshot.items);
    let summary_display_id = compact_summary_display_id_from_snapshot(&snapshot.items);
    assert_no_projected_compact_summary(&snapshot.items, &summary_display_id);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test(start_paused = true)]
async fn isolated_compact_falls_back_when_streamed_summary_contains_tool_markers() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.compact_summary = Some(CONTAMINATED_COMPACT_SUMMARY.to_string());
    client.stream_compact_summary = true;

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await
    .expect("staged compact should fall back instead of failing");

    assert_eq!(result, DEFAULT_COMPACTED_MESSAGE);
    let snapshot = session.live_display_snapshot().await;
    assert_no_contaminated_agent_message(&snapshot.items);
    assert_no_contaminated_summary_delta(&snapshot.items);
    let summary_display_id = compact_summary_display_id_from_snapshot(&snapshot.items);
    assert_no_projected_compact_summary(&snapshot.items, &summary_display_id);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert!(failures.stream_errors.is_empty());
    // The streamed contaminated preview is retracted before the retry; only
    // summary previews may be retracted.
    for retracted in &failures.retracted_item_ids {
        assert!(
            retracted.iter().all(|id| id.ends_with(":summary")),
            "only summary previews may be retracted: {retracted:?}"
        );
    }
}

fn count_warnings_containing(failures: &VisibleCompactFailures, needle: &str) -> usize {
    failures
        .warnings
        .iter()
        .filter(|warning| warning.contains(needle))
        .count()
}

const USABLE_RETRY_SUMMARY: &str = "## Current Goal\nRecovered handoff summary.\n\n## Next Steps\nContinue.";

async fn durable_compacted_message(session: &Session) -> Option<String> {
    session
        .live_thread()
        .expect("compact test session should be durable")
        .load_history(/*include_archived*/ false)
        .await
        .expect("load durable compact history")
        .items
        .iter()
        .rev()
        .find_map(|item| match item {
            RolloutItem::Compacted(compacted) => Some(compacted.message.clone()),
            _ => None,
        })
}

#[tokio::test]
async fn compact_retries_once_and_uses_recovered_summary() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    let summary_served_count = Arc::clone(&client.summary_served_count);
    client.implicit_fallback_on_first_request = true;
    client.compact_summaries = Some(vec![
        CONTAMINATED_COMPACT_SUMMARY.to_string(),
        USABLE_RETRY_SUMMARY.to_string(),
    ]);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await
    .expect("staged compact should succeed with a recovered summary");

    assert_eq!(result, USABLE_RETRY_SUMMARY);
    assert_eq!(
        summary_served_count.load(Ordering::SeqCst),
        2,
        "the compact summary should be sampled exactly twice"
    );
    assert_eq!(
        durable_compacted_message(&session).await.as_deref(),
        Some(USABLE_RETRY_SUMMARY)
    );
    let snapshot = session.live_display_snapshot().await;
    assert_no_contaminated_agent_message(&snapshot.items);
    assert_no_contaminated_summary_delta(&snapshot.items);

    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(
        count_warnings_containing(&failures, "usable summary"),
        0,
        "a recovered summary must not warn: {:?}",
        failures.warnings
    );
    assert!(failures.stream_errors.is_empty());
    // The first (contaminated) attempt's empty preview is retracted before the
    // retry; that is expected and must not leak as a summary.
    for retracted in &failures.retracted_item_ids {
        assert!(
            retracted.iter().all(|id| id.ends_with(":summary")),
            "only summary previews may be retracted: {retracted:?}"
        );
    }
}

#[tokio::test]
async fn compact_retries_once_then_warns_when_still_contaminated() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    let summary_served_count = Arc::clone(&client.summary_served_count);
    client.implicit_fallback_on_first_request = true;
    client.compact_summaries = Some(vec![
        CONTAMINATED_COMPACT_SUMMARY.to_string(),
        CONTAMINATED_COMPACT_SUMMARY.to_string(),
    ]);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await
    .expect("staged compact should still commit a checkpoint after a failed retry");

    assert_eq!(result, DEFAULT_COMPACTED_MESSAGE);
    assert_eq!(
        summary_served_count.load(Ordering::SeqCst),
        2,
        "the retry must happen exactly once"
    );
    assert_eq!(
        durable_compacted_message(&session).await.as_deref(),
        Some(DEFAULT_COMPACTED_MESSAGE)
    );
    let snapshot = session.live_display_snapshot().await;
    let summary_display_id = compact_summary_display_id_from_snapshot(&snapshot.items);
    assert_no_projected_compact_summary(&snapshot.items, &summary_display_id);
    assert_no_contaminated_agent_message(&snapshot.items);
    assert_no_contaminated_summary_delta(&snapshot.items);

    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(
        count_warnings_containing(&failures, "usable summary"),
        1,
        "exactly one unusable-summary warning is expected: {:?}",
        failures.warnings
    );
    assert!(failures.stream_errors.is_empty());
    for retracted in &failures.retracted_item_ids {
        assert!(
            retracted.iter().all(|id| id.ends_with(":summary")),
            "only summary previews may be retracted: {retracted:?}"
        );
    }
}

#[tokio::test]
async fn compact_does_not_retry_when_first_summary_is_usable() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (mut client, _request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    let summary_served_count = Arc::clone(&client.summary_served_count);
    client.implicit_fallback_on_first_request = true;
    client.compact_summary = Some(USABLE_RETRY_SUMMARY.to_string());

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
    )
    .await
    .expect("compact should succeed on the first attempt");

    assert_eq!(result, USABLE_RETRY_SUMMARY);
    assert_eq!(
        summary_served_count.load(Ordering::SeqCst),
        1,
        "a usable first summary must not trigger a retry"
    );
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(
        count_warnings_containing(&failures, "usable summary"),
        0,
        "a usable summary must not warn: {:?}",
        failures.warnings
    );
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test(start_paused = true)]
async fn ordinary_compact_keeps_retrying_http_until_success() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) =
        compact_fallback_client(/*http_failures*/ 2, /*invalid_model_input*/ false);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(Ordering::SeqCst), 5);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 3);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 1);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(failures.warnings.len(), 1);
    assert!(failures.warnings[0].contains("Long threads and multiple compactions"));
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test(start_paused = true)]
async fn staged_compact_keeps_retrying_http_until_success_without_emitting_errors() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) =
        compact_fallback_client(/*http_failures*/ 2, /*invalid_model_input*/ false);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(request_count.load(Ordering::SeqCst), 5);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 3);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 1);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert_eq!(failures.warnings.len(), 1);
    assert!(failures.warnings[0].contains("Long threads and multiple compactions"));
    assert!(failures.stream_errors.is_empty());
    assert!(failures.retracted_item_ids.is_empty());
}

#[tokio::test]
async fn ordinary_compact_cancellation_interrupts_http_retry_backoff() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) = compact_fallback_client(
        /*http_failures*/ usize::MAX,
        /*invalid_model_input*/ false,
    );
    let cancellation_token = tokio_util::sync::CancellationToken::new();
    let cancellation_for_compact = cancellation_token.clone();
    let cancellation_for_observer = cancellation_token.clone();

    let compact = run_test_compact_with_cancellation(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
        cancellation_for_compact,
    );
    // The first retry now waits the shared 30s base delay. Cancel while that
    // backoff is pending to prove the sleep is interruptible without waiting it
    // out in real time.
    let cancel_after_http_failure = async {
        loop {
            if request_count.load(Ordering::SeqCst) > 0 {
                cancellation_for_observer.cancel();
                break;
            }
            tokio::task::yield_now().await;
        }
    };

    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(compact, cancel_after_http_failure)
    })
    .await
    .expect("ordinary compact cancellation should interrupt retry backoff");

    assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
    // Cancellation lands during the first 30s backoff, before the HTTP retry.
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 0);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 0);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert!(failures.warnings.is_empty());
    assert!(failures.stream_errors.is_empty());
    assert_single_compaction_retraction(&failures);
}

#[tokio::test]
async fn staged_compact_cancellation_interrupts_http_retry_backoff() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) = compact_fallback_client(
        /*http_failures*/ usize::MAX,
        /*invalid_model_input*/ false,
    );
    let cancellation_token = tokio_util::sync::CancellationToken::new();
    let cancellation_for_compact = cancellation_token.clone();
    let cancellation_for_observer = cancellation_token.clone();

    let compact = run_test_compact_with_cancellation(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
        cancellation_for_compact,
    );
    // The first retry now waits the shared 30s base delay. Cancel while that
    // backoff is pending to prove the sleep is interruptible without waiting it
    // out in real time.
    let cancel_after_http_failure = async {
        loop {
            if request_count.load(Ordering::SeqCst) > 0 {
                cancellation_for_observer.cancel();
                break;
            }
            tokio::task::yield_now().await;
        }
    };

    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(compact, cancel_after_http_failure)
    })
    .await
    .expect("staged compact cancellation should interrupt the retry backoff");

    assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
    // Cancellation lands during the first 30s backoff, before the HTTP retry.
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 0);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 0);
    let failures = drain_visible_compact_failures(&rx);
    assert!(failures.errors.is_empty());
    assert!(failures.warnings.is_empty());
    assert!(failures.stream_errors.is_empty());
    assert_single_compaction_retraction(&failures);
}

#[tokio::test]
async fn staged_compact_cancellation_interrupts_isolated_sampling() {
    // The isolated sampling request itself can sit in a long retry backoff. The
    // staged path must cancel that await, not just the outer select around it.
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let (mut client, request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.pending_stream = true;
    let cancellation_token = tokio_util::sync::CancellationToken::new();
    let cancellation_for_compact = cancellation_token.clone();
    let cancellation_for_observer = cancellation_token.clone();

    let compact = run_test_compact_with_cancellation(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
        cancellation_for_compact,
    );
    let cancel_after_sampling_starts = async {
        loop {
            if request_count.load(Ordering::SeqCst) > 0 {
                cancellation_for_observer.cancel();
                break;
            }
            tokio::task::yield_now().await;
        }
    };

    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(compact, cancel_after_sampling_starts)
    })
    .await
    .expect("cancellation must interrupt the isolated sampling await");

    assert!(matches!(result, Err(ProtocolErr::TurnAborted)));
}

#[tokio::test]
async fn standalone_compact_emits_unrecoverable_invalid_model_input_once() {
    let (session, turn_context, rx) = compact_test_session_with_rx().await;
    let (client, request_count, http_request_count, fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ true);

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Manual,
        Vec::new(),
        client,
    )
    .await;

    assert!(matches!(result, Err(ProtocolErr::InvalidModelInput(_))));
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 0);
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 0);
    let failures = drain_visible_compact_failures(&rx);
    assert_eq!(failures.errors.len(), 1);
    assert!(failures.errors[0].contains("invalid compact input"));
    assert!(failures.warnings.is_empty());
    assert!(failures.stream_errors.is_empty());
    assert_single_compaction_retraction(&failures);
}

#[tokio::test]
async fn compact_retraction_retries_transient_durability_failures() {
    let attempts = Arc::new(AtomicUsize::new(0));
    let attempts_for_retraction = Arc::clone(&attempts);
    let result = retract_failed_compaction(
        move || {
            let attempt = attempts_for_retraction.fetch_add(1, Ordering::SeqCst);
            async move {
                if attempt < 2 {
                    Err(ProtocolErr::DurableCheckpointFailed(format!(
                        "transient retraction failure {attempt}"
                    )))
                } else {
                    Ok(())
                }
            }
        },
        &ProtocolErr::TurnAborted,
    )
    .await;

    assert!(result.is_ok());
    assert_eq!(attempts.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn compact_retraction_exhaustion_preserves_source_and_durability_errors() {
    let result = retract_failed_compaction(
        || async {
            Err(ProtocolErr::DurableCheckpointFailed(
                "injected retraction failure".to_string(),
            ))
        },
        &ProtocolErr::TurnAborted,
    )
    .await;

    assert!(matches!(
        result,
        Err(ProtocolErr::DurableCheckpointFailed(message))
            if message.contains("turn aborted")
                && message.contains("injected retraction failure")
                && message.contains("after 3 attempts")
    ));
}

#[tokio::test]
async fn process_compacted_history_replaces_developer_messages() {
    let compacted_history = vec![
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "stale permissions".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "summary".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "stale personality".to_string(),
            }],
            phase: None,
        },
    ];
    let (refreshed, mut expected) = process_compacted_history_with_test_session(
        compacted_history,
        /*previous_turn_settings*/ None,
    )
    .await;
    expected.push(ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    });
    assert_eq!(refreshed, expected);
}

#[test]
fn compact_prompt_control_item_is_not_a_user_message() {
    let prompt = "Custom prompt from COMPACT.md";
    let item = compact_prompt_control_item(prompt);

    match item {
        ResponseItem::Message { role, content, .. } => {
            assert_eq!(role, "developer");
            assert_eq!(
                content,
                vec![ContentItem::InputText {
                    text: prompt.to_string()
                }]
            );
        }
        other => panic!("expected compact prompt message, got {other:?}"),
    }
}

#[test]
fn compact_final_output_comes_from_current_compact_turn_only() {
    let prompt = "Summarize the conversation.";
    let history = vec![
        user_message("normal user message"),
        assistant_message("previous assistant reply"),
        compact_prompt_control_item(prompt),
        assistant_message("compact final output"),
    ];

    assert_eq!(
        compact_turn_final_output(&history, prompt).as_deref(),
        Some("compact final output")
    );
}

#[test]
fn compact_final_output_uses_custom_compact_prompt_control_item() {
    let prompt = "Custom compact prompt from COMPACT.md";
    let history = vec![
        user_message("normal user message"),
        compact_prompt_control_item(prompt),
        assistant_message("custom compact final output"),
    ];

    assert_eq!(
        compact_turn_final_output(&history, prompt).as_deref(),
        Some("custom compact final output")
    );
}

#[test]
fn compact_final_output_does_not_fall_back_to_previous_turn_assistant_message() {
    let prompt = "Summarize the conversation.";
    let history = vec![
        user_message("normal user message"),
        assistant_message("previous assistant reply"),
        compact_prompt_control_item(prompt),
    ];

    assert_eq!(compact_turn_final_output(&history, prompt), None);
}

#[tokio::test]
async fn process_compacted_history_reinjects_full_initial_context() {
    let compacted_history = vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    }];
    let (refreshed, mut expected) = process_compacted_history_with_test_session(
        compacted_history,
        /*previous_turn_settings*/ None,
    )
    .await;
    expected.push(ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    });
    assert_eq!(refreshed, expected);
}

#[test]
fn replacement_history_keeps_runtime_activity_initial_context_before_checkpoint() {
    let runtime_activity = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "<runtime_activity>\n  <running_commands count=\"1\" />\n</runtime_activity>"
                .to_string(),
        }],
        phase: None,
    };
    let checkpoint = user_message("summary");

    let replacement = prepend_initial_context_to_memory_checkpoint_history(
        vec![checkpoint.clone()],
        vec![runtime_activity.clone()],
    );

    assert_eq!(replacement, vec![runtime_activity, checkpoint]);
}

#[tokio::test]
async fn process_compacted_history_drops_non_user_content_messages() {
    let compacted_history = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: r#"# AGENTS.md instructions for /repo

<INSTRUCTIONS>
keep me updated
</INSTRUCTIONS>"#
                    .to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: r#"<environment_context>
  <cwd>/repo</cwd>
  <shell>zsh</shell>
</environment_context>"#
                    .to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: r#"<turn_aborted>
  <turn_id>turn-1</turn_id>
  <reason>interrupted</reason>
</turn_aborted>"#
                    .to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "summary".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "developer".to_string(),
            content: vec![ContentItem::InputText {
                text: "stale developer instructions".to_string(),
            }],
            phase: None,
        },
    ];
    let (refreshed, mut expected) = process_compacted_history_with_test_session(
        compacted_history,
        /*previous_turn_settings*/ None,
    )
    .await;
    expected.push(ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    });
    assert_eq!(refreshed, expected);
}

#[tokio::test]
async fn process_compacted_history_drops_legacy_warnings() {
    let latest_user = user_message("latest user");
    let compacted_history = vec![
        user_message(
            "Warning: The maximum number of unified exec processes you can keep open is 60 and you currently have 61 processes open. Reuse older processes or close them to prevent automatic pruning of old processes",
        ),
        user_message(
            "Warning: apply_patch was requested via exec_command. Use the apply_patch tool instead of exec_command.",
        ),
        user_message(
            "Warning: Your account was flagged for potentially high-risk cyber activity and this request was routed to gpt-5.2 as a fallback. To regain access to gpt-5.3-codex, apply for trusted access: https://chatgpt.com/cyber or learn more: https://developers.openai.com/codex/concepts/cyber-safety",
        ),
        latest_user.clone(),
    ];
    let (refreshed, initial_context) = process_compacted_history_with_test_session(
        compacted_history,
        /*previous_turn_settings*/ None,
    )
    .await;
    let mut expected = initial_context;
    expected.push(latest_user);
    assert_eq!(refreshed, expected);
}

#[tokio::test]
async fn process_compacted_history_inserts_context_before_last_real_user_message_only() {
    let compacted_history = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "older user".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: format!("{SUMMARY_PREFIX}\nsummary text"),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "latest user".to_string(),
            }],
            phase: None,
        },
    ];

    let (refreshed, initial_context) = process_compacted_history_with_test_session(
        compacted_history,
        /*previous_turn_settings*/ None,
    )
    .await;
    let mut expected = vec![
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: "older user".to_string(),
            }],
            phase: None,
        },
        ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText {
                text: format!("{SUMMARY_PREFIX}\nsummary text"),
            }],
            phase: None,
        },
    ];
    expected.extend(initial_context);
    expected.push(ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "latest user".to_string(),
        }],
        phase: None,
    });
    assert_eq!(refreshed, expected);
}

#[tokio::test]
async fn process_compacted_history_reinjects_model_switch_message() {
    let compacted_history = vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    }];
    let previous_turn_settings = PreviousTurnSettings {
        model: "previous-regular-model".to_string(),
    };

    let (refreshed, initial_context) = process_compacted_history_with_test_session(
        compacted_history,
        Some(&previous_turn_settings),
    )
    .await;

    let ResponseItem::Message { role, content, .. } = &initial_context[0] else {
        panic!("expected developer message");
    };
    assert_eq!(role, "developer");
    let [ContentItem::InputText { text }, ..] = content.as_slice() else {
        panic!("expected developer text");
    };
    assert!(text.contains("<model_switch>"));

    let mut expected = initial_context;
    expected.push(ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    });
    assert_eq!(refreshed, expected);
}

#[tokio::test]
async fn process_compacted_history_reinjects_user_instructions_into_initial_context() {
    let (session, mut turn_context) = crate::session::tests::make_session_and_context().await;
    turn_context.user_instructions = Some("Loaded from instruction_files".to_string());
    let mut config = turn_context.config.as_ref().clone();
    config.user_instructions = Some("Loaded from instruction_files".to_string());
    turn_context.config = Arc::new(config);
    session
        .set_user_instructions_for_test(Some("Loaded from instruction_files".to_string()))
        .await;
    let compacted_history = vec![ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: "summary".to_string(),
        }],
        phase: None,
    }];

    let refreshed = crate::compact::process_compacted_history(
        &session,
        &turn_context,
        compacted_history,
        InitialContextInjection::BeforeLastUserMessage,
    )
    .await;

    let initial_context_texts = refreshed
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { content, .. } => Some(
                content
                    .iter()
                    .filter_map(|part| match part {
                        ContentItem::InputText { text } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            ),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        initial_context_texts.contains("Loaded from instruction_files"),
        "expected reinjected initial context to preserve user instructions, got {initial_context_texts:?}"
    );
}

#[test]
fn prepend_initial_context_to_memory_checkpoint_history_keeps_checkpoint_block_contiguous() {
    let compacted_history = vec![
        user_message("recent user"),
        user_message(&format!("{SUMMARY_PREFIX}\nsummary text")),
        user_message("Memory checkpoint: current work\n# Current Work\n- item"),
    ];
    let initial_context = vec![ResponseItem::Message {
        id: None,
        role: "developer".to_string(),
        content: vec![ContentItem::InputText {
            text: "fresh permissions".to_string(),
        }],
        phase: None,
    }];

    let refreshed = prepend_initial_context_to_memory_checkpoint_history(
        compacted_history,
        initial_context.clone(),
    );

    let mut expected = initial_context;
    expected.push(user_message("recent user"));
    expected.push(user_message(&format!("{SUMMARY_PREFIX}\nsummary text")));
    expected.push(user_message(
        "Memory checkpoint: current work\n# Current Work\n- item",
    ));
    assert_eq!(refreshed, expected);
}

#[test]
fn compact_preserves_quarantine_when_retained_transaction_survives() {
    let call_id = "call-quarantined".to_string();
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id: call_id.clone(),
        }
        .into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[0].arguments".to_string()),
    };
    let previous_history = vec![
        ResponseItem::FunctionCall {
            id: None,
            name: "lookup".to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: call_id.clone(),
        },
        quarantine.clone(),
    ];
    let mut replacement_history = vec![ResponseItem::FunctionCall {
        id: None,
        name: "lookup".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id,
    }];

    reconcile_model_context_quarantines(&previous_history, &mut replacement_history);

    assert_eq!(replacement_history.last(), Some(&quarantine));
}

#[test]
fn persisted_post_compact_items_follow_reconciled_history_without_summary_seed() {
    let call_id = "call-quarantined".to_string();
    let summary = assistant_message("compact summary");
    let call = ResponseItem::FunctionCall {
        id: None,
        name: "lookup".to_string(),
        namespace: None,
        arguments: "{}".to_string(),
        call_id: call_id.clone(),
    };
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: ModelInputItemReference {
            kind: ModelInputItemKind::FunctionCall,
            call_id,
        }
        .into(),
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[0].arguments".to_string()),
    };
    let post_compact_history = vec![summary, call.clone(), quarantine.clone()];

    let persisted_items = persisted_post_compact_response_items(&post_compact_history);

    assert_eq!(persisted_items, vec![call, quarantine]);
}

#[test]
fn persisted_compacted_item_carries_post_compact_replacement_history() {
    let replacement_history = vec![user_message("fresh init context")];

    let compacted = persisted_compacted_item("summary".to_string(), replacement_history.clone());

    assert_eq!(compacted.message, "summary");
    assert_eq!(compacted.replacement_history, Some(replacement_history));
    assert_eq!(compacted.visible_replacement_history_len, None);
}

#[test]
fn compact_drops_quarantine_marker_when_no_transaction_fragment_survives() {
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: protocol::error::ModelContextQuarantineReference::ModelItem {
            kind: ModelInputItemKind::ToolSearchCall,
            call_id: None,
            item_id: None,
            fingerprint: "sha256:dropped".to_string(),
        },
        reason: "provider rejected transaction".to_string(),
        error_code: Some("invalid_value".to_string()),
        error_param: Some("input[0].arguments".to_string()),
    };
    let mut replacement_history = vec![quarantine];

    reconcile_model_context_quarantines(&[], &mut replacement_history);

    assert!(replacement_history.is_empty());
}

#[test]
fn compact_preserves_item_quarantine_when_fingerprinted_call_survives() {
    let call = ResponseItem::ToolSearchCall {
        id: None,
        call_id: None,
        status: Some("completed".to_string()),
        execution: "client".to_string(),
        arguments: serde_json::json!({"query": {"invalid": true}}),
    };
    let fingerprint = protocol::models::model_context_item_fingerprint(&call).expect("fingerprint");
    let quarantine = ResponseItem::ModelContextQuarantine {
        target: protocol::error::ModelContextQuarantineReference::ModelItem {
            kind: ModelInputItemKind::ToolSearchCall,
            call_id: None,
            item_id: None,
            fingerprint,
        },
        reason: "local parse failed".to_string(),
        error_code: Some("local_tool_call_parse_failed".to_string()),
        error_param: None,
    };
    let previous_history = vec![call.clone(), quarantine.clone()];
    let mut replacement_history = vec![call];

    reconcile_model_context_quarantines(&previous_history, &mut replacement_history);

    assert_eq!(replacement_history.last(), Some(&quarantine));
}

fn payload_too_large_error() -> ProtocolErr {
    ProtocolErr::UnexpectedStatus(protocol::error::UnexpectedResponseError {
        status: http::StatusCode::PAYLOAD_TOO_LARGE,
        body: "Failed to buffer the request body: length limit exceeded".to_string(),
        url: None,
        cf_ray: None,
        request_id: None,
        identity_authorization_error: None,
        identity_error_code: None,
    })
}

#[tokio::test]
async fn staged_compact_fails_cleanly_on_permanent_4xx_without_retrying() {
    // The receiver is unused here; keep the channel alive without warning.
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let (mut client, request_count, http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.permanent_error = Some(payload_too_large_error());

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        vec![user_message("protected current request")],
        client,
    )
    .await;

    let err = result.expect_err("a permanent 413 must fail the compact");
    assert!(matches!(
        err,
        ProtocolErr::UnexpectedStatus(ref status) if status.status == http::StatusCode::PAYLOAD_TOO_LARGE
    ));
    assert!(!err.is_retryable());
    // Exactly one attempt: no retry loop, no transport switch, no silent success.
    assert_eq!(request_count.load(Ordering::SeqCst), 1);
    assert_eq!(http_request_count.load(Ordering::SeqCst), 0);
}

/// A failed non-staged compact must not leave its prompt control item behind.
/// Otherwise every later pre-sampling compact appends one more copy and the
/// request body grows forever — the observed +2531 bytes per retry.
#[tokio::test]
async fn failed_non_staged_compact_does_not_accumulate_its_prompt_item() {
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let compact_prompt = turn_context.compact_prompt().to_string();
    let history_before = session.clone_history().await.raw_items().len();

    let (mut client, _request_count, _http, _fallback) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.permanent_error = Some(ProtocolErr::RequestBodyTooLarge {
        bytes: 9_000_000,
        limit: 8_000_000,
    });

    let result = run_test_compact(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        CompactionTrigger::Auto,
        Vec::new(),
        client,
    )
    .await;
    assert!(matches!(result, Err(ProtocolErr::RequestBodyTooLarge { .. })));

    let after_failure = session.clone_history().await;
    assert_eq!(
        after_failure.raw_items().len(),
        history_before,
        "a failed compact must restore history to its pre-attempt length"
    );
    assert!(
        !after_failure
            .raw_items()
            .iter()
            .any(|item| is_compact_prompt_control_item(item, &compact_prompt)),
        "the failed compact prompt control item must be removed"
    );
}

#[tokio::test(start_paused = true)]
async fn staged_compact_retry_budget_survives_transport_switch_reset() {
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let mut turn_context =
        Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(2);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let (mut client, request_count, _http_request_count, fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.always_retryable_error = true;
    client.always_switch_transport = true;

    let result = tokio::time::timeout(
        std::time::Duration::from_secs(60),
        run_test_compact(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            CompactionTrigger::Auto,
            vec![user_message("protected current request")],
            client,
        ),
    )
    .await
    .expect("retry budget must terminate staged compact");

    assert!(
        matches!(result, Err(ProtocolErr::RetryLimit(_))),
        "expected RetryLimit, got {result:?}"
    );
    // 1 initial attempt + exactly 2 retries, even though every switch succeeds.
    assert_eq!(request_count.load(Ordering::SeqCst), 3);
    // The first retry switches transport successfully (which resets the
    // short-term `retries` counter); the budget still stops the loop.
    assert_eq!(fallback_activations.load(Ordering::SeqCst), 1);
}

#[tokio::test(start_paused = true)]
#[serial_test::serial(retry_backoff_override)]
async fn staged_compact_with_unlimited_retries_stops_at_the_watchdog_deadline() {
    // Keep the production backoff schedule: the paused clock then reaches the
    // watchdog deadline in a handful of retries instead of hundreds of
    // thousands. Serialized with the tests that temporarily override the
    // global backoff.
    let (session, turn_context, _rx) = compact_test_session_with_rx().await;
    let mut turn_context = Arc::into_inner(turn_context).expect("single owner");
    let mut provider_info = turn_context.provider.info().clone();
    provider_info.stream_max_retries = Some(0);
    turn_context.provider =
        crate::test_support::create_model_provider_for_tests(provider_info, None);
    let turn_context = Arc::new(turn_context);

    let (mut client, request_count, _http_request_count, _fallback_activations) =
        compact_fallback_client(/*http_failures*/ 0, /*invalid_model_input*/ false);
    client.always_retryable_error = true;

    let result = tokio::time::timeout(
        crate::retry_watchdog::TURN_RETRY_TOTAL_TIMEOUT + std::time::Duration::from_secs(60),
        run_test_compact(
            Arc::clone(&session),
            Arc::clone(&turn_context),
            CompactionTrigger::Auto,
            vec![user_message("protected current request")],
            client,
        ),
    )
    .await
    .expect("the watchdog must terminate an unlimited staged compact retry loop");

    assert!(
        matches!(result, Err(ProtocolErr::RetryLimit(_))),
        "expected RetryLimit, got {result:?}"
    );
    assert!(request_count.load(Ordering::SeqCst) >= 2);
    assert!(turn_context.retry_watchdog.is_expired());
}
