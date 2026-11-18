//! Bounded positive clues, never an owner total or allocator accounting.
//! The shared provider gate is initialized once at app-server startup.
use std::mem::size_of;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::ReasoningItemContent;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::models::ResponseItem;
use protocol::protocol::RolloutItem;

pub(super) const ROOTS: usize = 16;
const STEPS: usize = 256;
const SAMPLES_PER_KIND: usize = 16;
static DISPLAY_SAMPLES: AtomicUsize = AtomicUsize::new(0);
static MODEL_SAMPLES: AtomicUsize = AtomicUsize::new(0);

/// Call under the existing owner lock. Gate-off must precede all owner reads.
pub(super) fn claim(attempted: &mut bool, nonempty: impl FnOnce() -> bool, model: bool) -> bool {
    claim_with(
        model_service::ProviderPhase::enabled(),
        attempted,
        nonempty,
        if model { &MODEL_SAMPLES } else { &DISPLAY_SAMPLES },
    )
}

pub(super) fn model_sample(
    attempted: &mut bool,
    history: &codex_context_manager::ContextManager,
) -> Option<Sample> {
    claim(attempted, || !history.raw_items().is_empty(), true)
        .then(|| Sample::model(history.raw_items(), history.raw_items_capacity()))
}

fn claim_with(
    enabled: bool,
    attempted: &mut bool,
    nonempty: impl FnOnce() -> bool,
    permits: &AtomicUsize,
) -> bool {
    if !enabled {
        return false;
    }
    if *attempted || !nonempty() {
        return false;
    }
    *attempted = true;
    let current = permits.load(Ordering::Relaxed);
    current < SAMPLES_PER_KIND
        && permits
            .compare_exchange(current, current + 1, Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
}

/// Evenly spaced direct indexes, including both endpoints; no payload scan.
pub(super) fn index(len: usize, count: usize, slot: usize) -> usize {
    if count <= 1 {
        return 0;
    }
    let span = len - 1;
    let denominator = count - 1;
    slot * (span / denominator) + slot * (span % denominator) / denominator
}

#[derive(Debug, Default)]
pub(super) struct Sample {
    // kind 0 = display, 1 = raw model history. No owner identity.
    kind: u8,
    pub(super) top_level_vec_capacity_bytes: usize,
    pub(super) root_population: usize,
    pub(super) roots_selected: usize,
    pub(super) roots_examined: usize,
    sampled_subtree_capacity_bytes: usize,
    visited_steps: usize,
    unsupported_seen: usize,
    truncated: bool,
    overflow: bool,
}

impl Sample {
    pub(super) fn new<T>(kind: u8, capacity: usize, len: usize) -> Self {
        let bytes = capacity.checked_mul(size_of::<T>());
        Self {
            kind,
            top_level_vec_capacity_bytes: bytes.unwrap_or(usize::MAX),
            root_population: len,
            roots_selected: len.min(ROOTS),
            truncated: len > ROOTS,
            overflow: bytes.is_none(),
            ..Self::default()
        }
    }

    pub(super) fn root(&mut self, f: impl FnOnce(&mut Walker<'_>)) {
        self.roots_examined += 1;
        // Partition the entire budget; root scheduling itself costs one step.
        let mut walker = Walker { sample: self, remaining: STEPS / ROOTS };
        if walker.step() {
            f(&mut walker);
        }
    }

    pub(super) fn model(items: &[ResponseItem], capacity: usize) -> Self {
        let mut sample = Self::new::<ResponseItem>(1, capacity, items.len());
        // Reference TurnContext and all non-whitelisted graphs remain unknown.
        sample.unsupported_seen = 1;
        for slot in 0..sample.roots_selected {
            let item = &items[index(items.len(), sample.roots_selected, slot)];
            sample.root(|walker| walker.response(item));
        }
        sample
    }

    pub(super) fn emit(self) {
        tracing::warn!(
            target: "codex_otel.trace_safe.payload_capacity",
            parent: None,
            event = "payload_capacity_sample",
            schema = 1_u64,
            owner_kind = self.kind,
            top_level_vec_capacity_bytes = self.top_level_vec_capacity_bytes,
            root_population = self.root_population,
            roots_selected = self.roots_selected,
            roots_examined = self.roots_examined,
            sampled_subtree_capacity_bytes = self.sampled_subtree_capacity_bytes,
            visited_steps = self.visited_steps,
            unsupported_seen = self.unsupported_seen,
            truncated = u8::from(self.truncated),
            overflow = u8::from(self.overflow),
            root_budget = ROOTS,
            step_budget = STEPS,
            process_sample_cap = 2 * SAMPLES_PER_KIND,
            partial_first_observation = 1_u64,
            unobserved_owners_unknown = 1_u64,
        );
    }
}

pub(super) struct Walker<'a> {
    sample: &'a mut Sample,
    remaining: usize,
}

impl Walker<'_> {
    fn step(&mut self) -> bool {
        if self.remaining == 0 {
            self.sample.truncated = true;
            return false;
        }
        self.remaining -= 1;
        self.sample.visited_steps += 1;
        true
    }

    fn add(&mut self, capacity: usize, element_size: usize) {
        let bytes = capacity.checked_mul(element_size);
        let sum = bytes.and_then(|bytes| self.sample.sampled_subtree_capacity_bytes.checked_add(bytes));
        self.sample.overflow |= sum.is_none();
        self.sample.sampled_subtree_capacity_bytes = sum.unwrap_or(usize::MAX);
    }

    fn string(&mut self, value: &String) {
        if self.step() {
            self.add(value.capacity(), 1);
        }
    }

    pub(super) fn vector<T>(&mut self, values: &Vec<T>, mut visit: impl FnMut(&mut Self, &T)) {
        if !self.step() {
            return;
        }
        self.add(values.capacity(), size_of::<T>());
        let count = values.len().min(ROOTS);
        if values.len() > count {
            self.sample.truncated = true;
        }
        for slot in 0..count {
            // Index selection and the inspected element are one budgeted edge.
            if !self.step() {
                break;
            }
            visit(self, &values[index(values.len(), count, slot)]);
        }
    }

    pub(super) fn rollout(&mut self, item: &RolloutItem) {
        match item {
            RolloutItem::ResponseItem(item) => self.response(item),
            RolloutItem::Compacted(item) => {
                self.string(&item.message);
                if let Some(items) = &item.replacement_history {
                    self.vector(items, Self::response);
                }
            }
            _ => self.sample.unsupported_seen += 1,
        }
    }

    fn content(&mut self, item: &ContentItem) {
        match item {
            ContentItem::InputText { text } | ContentItem::OutputText { text } => self.string(text),
            ContentItem::InputImage { image_url, .. } => self.string(image_url),
        }
    }

    fn output(&mut self, output: &FunctionCallOutputBody) {
        match output {
            FunctionCallOutputBody::Text(text) => self.string(text),
            FunctionCallOutputBody::ContentItems(items) => self.vector(items, |walker, item| {
                match item {
                    FunctionCallOutputContentItem::InputText { text } => walker.string(text),
                    FunctionCallOutputContentItem::InputImage { image_url, .. } => walker.string(image_url),
                }
            }),
        }
    }

    fn response(&mut self, item: &ResponseItem) {
        match item {
            ResponseItem::Message { content, .. }
            | ResponseItem::CodeModeCellNotification { content, .. } => {
                self.vector(content, Self::content);
                // IDs, role and other non-payload fields are deliberately omitted.
                self.sample.unsupported_seen += 1;
            }
            ResponseItem::Reasoning { summary, content, encrypted_content, .. } => {
                self.vector(summary, |walker, item| match item {
                    ReasoningItemReasoningSummary::SummaryText { text } => walker.string(text),
                });
                if let Some(content) = content {
                    self.vector(content, |walker, item| match item {
                        ReasoningItemContent::ReasoningText { text }
                        | ReasoningItemContent::Text { text } => walker.string(text),
                    });
                }
                if let Some(text) = encrypted_content {
                    self.string(text);
                }
                self.sample.unsupported_seen += 1;
            }
            ResponseItem::FunctionCall { arguments, .. } => {
                self.string(arguments);
                self.sample.unsupported_seen += 1;
            }
            ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. } => {
                self.output(&output.body);
                self.sample.unsupported_seen += 1;
            }
            _ => self.sample.unsupported_seen += 1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::CompactedItem;
    use tracing_subscriber::prelude::*;

    fn message(text: String) -> ResponseItem {
        ResponseItem::Message {
            id: Some("PRIVATE-ID".into()),
            role: "PRIVATE-ROLE".into(),
            content: vec![ContentItem::OutputText { text }],
            phase: None,
        }
    }

    #[test]
    fn capacity_probe_off_empty_once_and_cap() {
        let permits = AtomicUsize::new(0);
        let mut attempted = false;
        assert!(!claim_with(false, &mut attempted, || panic!("off read owner"), &permits));
        assert!(!attempted);
        assert_eq!(permits.load(Ordering::Relaxed), 0);
        assert!(!claim_with(true, &mut attempted, || false, &permits));
        assert!(!attempted);
        assert!(claim_with(true, &mut attempted, || true, &permits));
        assert!(!claim_with(true, &mut attempted, || panic!("already sampled"), &permits));
        for _ in 1..SAMPLES_PER_KIND {
            assert!(claim_with(true, &mut false, || true, &permits));
        }
        let mut exhausted = false;
        assert!(!claim_with(true, &mut exhausted, || true, &permits));
        assert!(exhausted);
        assert_eq!(permits.load(Ordering::Relaxed), SAMPLES_PER_KIND);
    }

    #[test]
    fn capacity_probe_concurrent_permits_never_exceed_cap() {
        let permits = AtomicUsize::new(0);
        let successes = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..64 {
                scope.spawn(|| {
                    let mut attempted = false;
                    if claim_with(true, &mut attempted, || true, &permits) {
                        successes.fetch_add(1, Ordering::Relaxed);
                    }
                    assert!(attempted);
                    assert!(!claim_with(true, &mut attempted, || panic!("retry"), &permits));
                });
            }
        });
        assert!(successes.load(Ordering::Relaxed) <= SAMPLES_PER_KIND);
        assert_eq!(successes.load(Ordering::Relaxed), permits.load(Ordering::Relaxed));
    }

    #[test]
    fn capacity_probe_indexes_and_work_are_bounded() {
        for len in [1, 2, 16, 17, 1_000_000, usize::MAX] {
            let count = len.min(ROOTS);
            let mut previous = None;
            for slot in 0..count {
                let selected = index(len, count, slot);
                assert!(selected < len);
                assert!(previous.is_none_or(|previous| selected > previous));
                previous = Some(selected);
            }
            assert_eq!(index(len, count, 0), 0);
            if count > 1 {
                assert_eq!(index(len, count, count - 1), len - 1);
            }
        }
        let items = (0..1000)
            .map(|_| ResponseItem::Message {
                id: None,
                role: String::new(),
                content: (0..1000).map(|_| ContentItem::OutputText { text: "x".into() }).collect(),
                phase: None,
            })
            .collect::<Vec<_>>();
        let sample = Sample::model(&items, items.capacity());
        assert_eq!(sample.roots_examined, ROOTS);
        assert!(sample.visited_steps <= STEPS);
        assert!(sample.truncated);
        assert_eq!(sample.top_level_vec_capacity_bytes, items.capacity() * size_of::<ResponseItem>());
    }

    #[test]
    fn capacity_probe_large_reserved_string_physical_checkpoint_and_blind_spots() {
        use crate::session::display_history::DisplayRolloutItems;
        let mut text = String::with_capacity(64 * 1024 * 1024);
        text.push('x');
        let text_capacity = text.capacity();
        let items = vec![message(text)];
        let expected = text_capacity + size_of::<ContentItem>();
        let model = Sample::model(&items, items.capacity());
        assert_eq!(model.sampled_subtree_capacity_bytes, expected);
        assert!(!model.truncated);
        assert!(model.unsupported_seen > 0);
        let ordinary = DisplayRolloutItems::from(vec![
            RolloutItem::ResponseItem(message(String::with_capacity(text_capacity))),
        ]);
        assert_eq!(ordinary.measure_capacity().sampled_subtree_capacity_bytes,
            size_of::<RolloutItem>() + size_of::<ContentItem>() + text_capacity);

        let mut checkpoint = vec![RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: Some(items),
            visible_replacement_history_len: None,
        })];
        // append_checkpoint validates these independently owned virtual posts,
        // but the display owner discards them and keeps only nested replacement.
        let RolloutItem::Compacted(compact) = &checkpoint[0] else { unreachable!() };
        let post = compact.replacement_history.as_ref().unwrap().iter().cloned()
            .map(RolloutItem::ResponseItem).collect::<Vec<_>>();
        checkpoint.extend(post);
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&checkpoint);
        let sample = display.measure_capacity();
        // clone() need not preserve the input string's spare capacity.
        let RolloutItem::Compacted(stored) = display.stored_at(0).unwrap() else { unreachable!() };
        let replacement = stored.replacement_history.as_ref().unwrap();
        let ResponseItem::Message { content, .. } = &replacement[0] else { unreachable!() };
        let ContentItem::OutputText { text } = &content[0] else { unreachable!() };
        let expected = stored.message.capacity()
            + replacement.capacity() * size_of::<ResponseItem>()
            + content.capacity() * size_of::<ContentItem>() + text.capacity();
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert_eq!(display.materializations(), (0, 0));
        let independent = message("same".into());
        let copies = vec![independent.clone(), independent];
        assert_eq!(Sample::model(&copies, copies.capacity()).sampled_subtree_capacity_bytes,
            2 * (size_of::<ContentItem>() + 4));

        let mut opaque = vec![ResponseItem::Other];
        let sample = Sample::model(&opaque, opaque.capacity());
        assert_eq!(sample.sampled_subtree_capacity_bytes, 0);
        assert!(sample.unsupported_seen > 0);
        // A first observation is not a maximum: later growth is deliberately not sampled.
        let permits = AtomicUsize::new(0);
        let mut attempted = false;
        assert!(claim_with(true, &mut attempted, || true, &permits));
        opaque.push(message(String::with_capacity(1024 * 1024)));
        assert!(!claim_with(true, &mut attempted, || panic!("later graph scan"), &permits));
    }

    #[tokio::test]
    #[serial_test::serial(compact_trigger_trace)]
    async fn capacity_probe_real_gate_hooks_and_sqlite_privacy() {
        let home = tempfile::tempdir().unwrap();
        let diagnostics = home.path().join("diagnostics");
        std::fs::create_dir(&diagnostics).unwrap();
        struct Reset(std::path::PathBuf);
        impl Drop for Reset {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("diagnostics/provider-phase-trace.flag"));
                model_service::initialize_provider_phase_trace(&self.0);
            }
        }
        let _reset = Reset(home.path().to_path_buf());
        model_service::initialize_provider_phase_trace(home.path());
        let (session, _) = crate::session::tests::make_session_and_context().await;
        {
            let mut state = session.state.lock().await;
            state.history.replace(vec![message("PRIVATE-BODY".into())]);
        }
        session.replace_display_rollout_items(vec![
            RolloutItem::ResponseItem(message("PRIVATE-BODY".into())),
        ]).await;
        session.live_display_snapshot().await;
        assert!(!session.state.lock().await.capacity_sample_attempted);

        let runtime = state::StateRuntime::init(home.path().to_path_buf(), "test".into()).await.unwrap();
        let layer = state::log_db::start(runtime.clone());
        let subscriber = tracing_subscriber::registry().with(layer.clone());
        let guard = subscriber.set_default();
        let span = tracing::warn_span!("PRIVATE-PARENT", thread_id = "PRIVATE-ID", path = "PRIVATE-PATH");
        std::fs::write(diagnostics.join("provider-phase-trace.flag"), b"1").unwrap();
        assert!(model_service::initialize_provider_phase_trace(home.path()));
        {
            // No await under an entered span; the synchronous model hook and
            // actual emitter must explicitly detach from this sensitive parent.
            let mut attempted = false;
            let mut history = codex_context_manager::ContextManager::new();
            history.replace(vec![message("PRIVATE-BODY".into())]);
            span.in_scope(|| model_sample(&mut attempted, &history).unwrap().emit());
        }
        session.live_display_snapshot().await;
        assert!(session.state.lock().await.capacity_sample_attempted);
        // The second read must not emit again for the same owners.
        session.live_display_snapshot().await;
        layer.flush().await;
        drop(guard);
        let rows = runtime.query_logs(&state::LogQuery { limit: Some(100), ..Default::default() }).await.unwrap();
        let samples = rows.iter().filter(|row| row.target == "codex_otel.trace_safe.payload_capacity").collect::<Vec<_>>();
        assert_eq!(samples.len(), 3);
        for row in samples {
            assert!(row.thread_id.is_none());
            let text = row.message.as_deref().unwrap();
            assert!(!text.contains("PRIVATE"));
            assert!(text.contains("event=\"payload_capacity_sample\""));
            assert!(text.contains("schema=1"));
            // Only the fixed event label is a string; every other value is numeric.
            let values = text.replace("event=\"payload_capacity_sample\"", "");
            for field in values.split_whitespace() {
                let (_, value) = field.split_once('=').unwrap();
                assert!(value.bytes().all(|byte| byte.is_ascii_digit()), "{field}");
            }
        }
        // Replacement can rearm display, but both process counters stay bounded.
        assert!(DISPLAY_SAMPLES.load(Ordering::Relaxed) <= SAMPLES_PER_KIND);
        assert!(MODEL_SAMPLES.load(Ordering::Relaxed) <= SAMPLES_PER_KIND);
    }

    /// Same-fixture real Session snapshot elapsed cost, including ordinary
    /// projection work, both owner hooks, emit, enqueue and SQLite flush.
    /// No model/provider requests or installed logs. Run in its own process.
    #[tokio::test]
    #[serial_test::serial(compact_trigger_trace)]
    #[ignore = "explicit bounded observer measurement"]
    async fn capacity_probe_measure_observer_elapsed() {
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
        let runtime = state::StateRuntime::init(home.path().to_path_buf(), "test".into()).await.unwrap();
        let layer = state::log_db::start(runtime.clone());
        let subscriber = tracing_subscriber::registry().with(layer.clone());
        let _guard = subscriber.set_default();
        let mut measurements = Vec::new();
        for round in 0..10 {
            // Prepare owners outside the measurement; each pair uses the same
            // Session, raw history, display history and sink in both modes.
            let (session, _) = crate::session::tests::make_session_and_context().await;
            let reserved = || {
                let mut text = String::with_capacity(64 * 1024 * 1024);
                text.push('x');
                text
            };
            let model_text = reserved();
            let display_text = reserved();
            let model_string_capacity_bytes = model_text.capacity();
            let display_string_capacity_bytes = display_text.capacity();
            session.state.lock().await.history.replace(vec![message(model_text)]);
            session.replace_display_rollout_items(vec![
                RolloutItem::ResponseItem(message(display_text)),
            ]).await;
            for enabled in if round % 2 == 0 { [false, true] } else { [true, false] } {
                if enabled {
                    std::fs::write(&flag, b"1").unwrap();
                } else {
                    let _ = std::fs::remove_file(&flag);
                }
                assert_eq!(model_service::initialize_provider_phase_trace(home.path()), enabled);
                let started = std::time::Instant::now();
                let snapshot = session.live_display_snapshot().await;
                layer.flush().await;
                let elapsed_ns = started.elapsed().as_nanos();
                assert_eq!(snapshot.items.len(), 1);
                measurements.push(serde_json::json!({
                    "round": round, "enabled": enabled,
                    "elapsed_ns_including_snapshot_emit_and_sqlite_flush": elapsed_ns,
                    "model_string_capacity_bytes": model_string_capacity_bytes,
                    "display_string_capacity_bytes": display_string_capacity_bytes,
                }));
            }
        }
        let output = std::env::var_os("MORPHEUS_CAPACITY_MEASURE_OUT").expect("explicit report path");
        std::fs::write(output, serde_json::to_vec_pretty(&serde_json::json!({
            "fixture": "same-session-pair-one-message-each-in-display-and-raw-model",
            "requested_string_capacity_bytes_per_owner": 64 * 1024 * 1024,
            "message_text_len": 1,
            "max_roots": ROOTS, "max_steps": STEPS,
            "samples_per_enabled_round": 2,
            "scope": "whole-live-display-snapshot-plus-real-logdb-flush",
            "measurements": measurements,
        })).unwrap()).unwrap();
        // Ensure measurement does not accidentally become a no-subscriber run.
        layer.flush().await;
        let rows = runtime.query_logs(&state::LogQuery { limit: Some(1000), ..Default::default() }).await.unwrap();
        assert_eq!(rows.iter().filter(|row| row.target == "codex_otel.trace_safe.payload_capacity").count(), 20);
    }
}
