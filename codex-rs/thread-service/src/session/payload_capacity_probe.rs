//! Bounded positive clues, never an owner total or allocator accounting.
//! The shared provider gate is initialized once at app-server startup.
use std::mem::size_of;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use protocol::ThreadId;
use protocol::items::InjectedContextItem;
use protocol::items::InjectedContextSection;
use protocol::items::TurnItem;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::ReasoningItemContent;
use protocol::models::ReasoningItemReasoningSummary;
use protocol::models::ResponseItem;
use protocol::protocol::EventMsg;
use protocol::protocol::InitContextSnapshot;
use protocol::protocol::RolloutItem;
use protocol::protocol::TurnContextItem;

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
        let selected = self.roots_selected;
        let slot = self.roots_examined;
        if selected == 0 || selected > ROOTS || slot >= selected {
            return;
        }
        let lane = STEPS / selected + usize::from(slot < STEPS % selected);
        self.roots_examined += 1;
        // Statically partition across actual roots, including scheduling.
        // Unused steps stay in their lane; roots_selected is stable per sample.
        let mut walker = Walker { sample: self, remaining: lane };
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

    pub(super) fn emit(self, owner: ThreadId) {
        tracing::warn!(
            target: "codex_otel.trace_safe.payload_capacity",
            parent: None,
            thread_id = %owner,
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

    fn vector_backing<T>(&mut self, values: &Vec<T>) -> bool {
        if !self.step() {
            return false;
        }
        self.add(values.capacity(), size_of::<T>());
        true
    }

    fn vector_elements<T>(&mut self, values: &[T], mut visit: impl FnMut(&mut Self, &T)) {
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

    pub(super) fn vector<T>(&mut self, values: &Vec<T>, visit: impl FnMut(&mut Self, &T)) {
        if self.vector_backing(values) {
            self.vector_elements(values, visit);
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
            RolloutItem::TurnContext(context) => self.turn_context(context),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
                TurnItem::InjectedContext(item) => self.injected(item),
                _ => self.sample.unsupported_seen += 1,
            },
            _ => self.sample.unsupported_seen += 1,
        }
    }

    fn turn_context(&mut self, context: &TurnContextItem) {
        // Paths, metadata, policies, schema and other owned graphs stay unknown.
        self.sample.unsupported_seen += 1;
        if let Some(text) = &context.user_instructions {
            self.string(text);
        }
        if let Some(text) = &context.developer_instructions {
            self.string(text);
        }
        if let Some(snapshot) = &context.init_context_snapshot {
            self.snapshot(snapshot);
        }
    }

    fn snapshot(&mut self, snapshot: &InitContextSnapshot) {
        // Count independent physical Vec backings before any text branch can
        // exhaust the lane. These are owned clones, never aliases by ID/text.
        let developer = self.vector_backing(&snapshot.developer_sections);
        let contextual = self.vector_backing(&snapshot.contextual_user_sections);
        let prepared = snapshot.prepared_display_item.as_ref().is_some_and(|item| {
            self.sample.unsupported_seen += 1; // omitted item metadata
            self.vector_backing(&item.sections)
        });
        let assembly = snapshot.assembly.as_ref().is_some_and(|item| {
            self.sample.unsupported_seen += 1; // omitted envelope metadata
            self.vector_backing(&item.sections)
        });
        if let Some(item) = &snapshot.prepared_display_item {
            // These Strings are independent of the sections Vec admission.
            self.string(&item.title);
            self.string(&item.preview);
            if prepared {
                self.vector_elements(&item.sections, Self::section);
            }
        }
        if assembly && let Some(item) = &snapshot.assembly {
            self.vector_elements(&item.sections, Self::section);
        }
        if developer {
            self.vector_elements(&snapshot.developer_sections, Self::string);
        }
        if contextual {
            self.vector_elements(&snapshot.contextual_user_sections, Self::string);
        }
    }

    fn injected(&mut self, item: &InjectedContextItem) {
        self.sample.unsupported_seen += 1; // omitted item metadata
        self.string(&item.title);
        self.string(&item.preview);
        self.vector(&item.sections, Self::section);
    }

    fn section(&mut self, section: &InjectedContextSection) {
        self.string(&section.text);
        self.sample.unsupported_seen += 1; // omitted section metadata
        if section.structured.is_some() {
            // Vec slots already include inline enums; nested heap stays unknown.
            self.sample.unsupported_seen += 1;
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
    use tracing::Instrument;
    use tracing_subscriber::prelude::*;

    fn message(text: String) -> ResponseItem {
        ResponseItem::Message {
            id: Some("PRIVATE-ID".into()),
            role: "PRIVATE-ROLE".into(),
            content: vec![ContentItem::OutputText { text }],
            phase: None,
        }
    }

    fn reserved(text: &str, capacity: usize) -> String {
        let mut value = String::with_capacity(capacity);
        value.push_str(text);
        value
    }

    fn section(text: String) -> InjectedContextSection {
        InjectedContextSection {
            id: Some("PRIVATE-ID".into()), kind: "PRIVATE-KIND".into(),
            channel: Some("PRIVATE-CHANNEL".into()), placement: Some("PRIVATE-PLACEMENT".into()),
            order: Some(0), label: "PRIVATE-LABEL".into(), text, structured: None,
        }
    }

    fn injected(sections: Vec<InjectedContextSection>) -> InjectedContextItem {
        InjectedContextItem {
            id: "PRIVATE-ID".into(), kind: None,
            injection_reason: Some("PRIVATE-REASON".into()),
            title: reserved("PRIVATE-TITLE", 64), preview: reserved("PRIVATE-PREVIEW", 128),
            sections,
        }
    }

    fn test_context(snapshot: Option<InitContextSnapshot>) -> TurnContextItem {
        TurnContextItem {
            turn_id: Some("PRIVATE-ID".into()), trace_id: None, cwd: "/PRIVATE-PATH".into(),
            current_date: None, timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            permission_profile: None, network: None, file_system_sandbox_policy: None,
            model: "PRIVATE-MODEL".into(), personality: None, collaboration_mode: None,
            realtime_active: None, effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None, developer_instructions: None,
            init_context_snapshot: snapshot, final_output_json_schema: None,
            truncation_policy: None,
        }
    }

    fn snapshot() -> InitContextSnapshot {
        let item = injected(vec![section(reserved("same", 256))]);
        // Legacy shape: the envelope still carries its own section copy. New
        // snapshots persist an empty envelope, which
        // `capacity_probe_context_optional_projection_and_prepared_starvation`
        // and `capacity_probe_empty_assembly_matches_prepared_only` cover.
        // Equal IDs/text from clone are still independent owned allocations.
        let assembly = protocol::protocol::InjectedContextEnvelope {
            id: item.id.clone(), injection_reason: item.injection_reason.clone(),
            sections: item.sections.clone(),
        };
        InitContextSnapshot {
            developer_sections: vec![reserved("same", 1024)],
            contextual_user_sections: vec![reserved("same", 2048)],
            prepared_display_item: Some(item), assembly: Some(assembly),
        }
    }

    fn snapshot_backings(snapshot: &InitContextSnapshot) -> usize {
        snapshot.developer_sections.capacity() * size_of::<String>()
            + snapshot.contextual_user_sections.capacity() * size_of::<String>()
            + snapshot.prepared_display_item.as_ref().unwrap().sections.capacity()
                * size_of::<InjectedContextSection>()
            + snapshot.assembly.as_ref().unwrap().sections.capacity()
                * size_of::<InjectedContextSection>()
    }

    /// Text capacity of every sampled section in a prepared/envelope pair.
    ///
    /// The walker samples at most `ROOTS` elements, spaced by
    /// [`super::index`], and never indexes an empty Vec, so tests must derive
    /// expected text bytes the same way instead of assuming `sections[0]`
    /// exists.
    fn sampled_section_text_bytes(sections: &[InjectedContextSection]) -> usize {
        let count = sections.len().min(ROOTS);
        (0..count)
            .map(|slot| sections[super::index(sections.len(), count, slot)].text.capacity())
            .sum()
    }

    fn group_sample(items: &Vec<RolloutItem>) -> Sample {
        group_sample_with_roots(items, 1)
    }

    fn group_sample_with_roots(items: &Vec<RolloutItem>, roots: usize) -> Sample {
        let mut sample = Sample::new::<RolloutItem>(0, roots, roots);
        // Same root/Items-Vec/rollout-edge costs as an ordinary display group.
        // Items inside one group are not additional top-level roots.
        sample.root(|walker| walker.vector(items, Walker::rollout));
        sample
    }

    fn completed(item: InjectedContextItem) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(protocol::protocol::ItemCompletedEvent {
            thread_id: serde_json::from_str("\"00000000-0000-4000-8000-000000000123\"").unwrap(),
            turn_id: "PRIVATE-TURN".into(), item: TurnItem::InjectedContext(item),
            completed_at_ms: 0,
        }))
    }

    #[test]
    fn capacity_probe_context_shells_precede_leaves_and_obey_lane() {
        let mut context = test_context(Some(snapshot()));
        context.user_instructions = Some(reserved("PRIVATE-USER", 4096));
        context.developer_instructions = Some(reserved("PRIVATE-DEVELOPER", 8192));
        let snapshot = context.init_context_snapshot.as_ref().unwrap();
        let prepared = snapshot.prepared_display_item.as_ref().unwrap();
        let expected = size_of::<RolloutItem>()
            + context.user_instructions.as_ref().unwrap().capacity()
            + context.developer_instructions.as_ref().unwrap().capacity()
            + snapshot_backings(snapshot) + prepared.title.capacity() + prepared.preview.capacity()
            + sampled_section_text_bytes(&prepared.sections)
            + sampled_section_text_bytes(&snapshot.assembly.as_ref().unwrap().sections);
        let items = vec![RolloutItem::TurnContext(context)];
        let sample = group_sample_with_roots(&items, ROOTS);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert_eq!(sample.visited_steps, 16);
        assert!(sample.truncated);
        assert!(sample.unsupported_seen > 0);
        // The four shells survived; dev/contextual leaves did not. A failed
        // developer String step after edge16 must not add its large reserve.
        let RolloutItem::TurnContext(context) = &items[0] else { unreachable!() };
        let mut direct = Sample::new::<RolloutItem>(0, 1, 1);
        direct.root(|walker| walker.snapshot(context.init_context_snapshot.as_ref().unwrap()));
        let snapshot = context.init_context_snapshot.as_ref().unwrap();
        let prepared = snapshot.prepared_display_item.as_ref().unwrap();
        assert_eq!(direct.visited_steps, 15);
        assert!(!direct.truncated);
        assert_eq!(direct.sampled_subtree_capacity_bytes,
            snapshot_backings(snapshot) + prepared.title.capacity() + prepared.preview.capacity()
                + sampled_section_text_bytes(&prepared.sections)
                + sampled_section_text_bytes(&snapshot.assembly.as_ref().unwrap().sections)
                + snapshot.developer_sections[0].capacity()
                + snapshot.contextual_user_sections[0].capacity());
        let adaptive = group_sample(&items);
        assert_eq!(adaptive.visited_steps, 19);
        assert_eq!(adaptive.sampled_subtree_capacity_bytes,
            direct.sampled_subtree_capacity_bytes + size_of::<RolloutItem>()
                + context.user_instructions.as_ref().unwrap().capacity()
                + context.developer_instructions.as_ref().unwrap().capacity());
        assert!(!adaptive.truncated);
    }

    #[test]
    fn capacity_probe_context_empty_reserved_and_optional_graphs() {
        let mut snapshot = snapshot();
        snapshot.developer_sections = Vec::with_capacity(3);
        snapshot.contextual_user_sections = Vec::with_capacity(5);
        let prepared = snapshot.prepared_display_item.as_mut().unwrap();
        prepared.sections = Vec::with_capacity(7);
        prepared.title = String::new();
        prepared.preview = String::new();
        snapshot.assembly.as_mut().unwrap().sections = Vec::with_capacity(9);
        let expected = size_of::<RolloutItem>() + snapshot_backings(&snapshot);
        let mut context = test_context(Some(snapshot));
        context.user_instructions = Some(String::new());
        context.developer_instructions = Some(String::new());
        let sample = group_sample(&vec![RolloutItem::TurnContext(context)]);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert_eq!(sample.visited_steps, 11);
        assert!(!sample.truncated);
        assert!(sample.unsupported_seen > 0);

        let mut context = test_context(None);
        context.user_instructions = Some(reserved("x", 65536));
        context.developer_instructions = Some(reserved("", 1024));
        let expected = size_of::<RolloutItem>()
            + context.user_instructions.as_ref().unwrap().capacity()
            + context.developer_instructions.as_ref().unwrap().capacity();
        let sample = group_sample(&vec![RolloutItem::TurnContext(context)]);
        assert_eq!(sample.visited_steps, 5);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(!sample.truncated);

        let mut snapshot = InitContextSnapshot::default();
        snapshot.developer_sections.push(reserved("x", 512));
        snapshot.contextual_user_sections.push(reserved("y", 1024));
        let expected = size_of::<RolloutItem>()
            + (snapshot.developer_sections.capacity() + snapshot.contextual_user_sections.capacity())
                * size_of::<String>()
            + snapshot.developer_sections[0].capacity() + snapshot.contextual_user_sections[0].capacity();
        let sample = group_sample(&vec![RolloutItem::TurnContext(test_context(Some(snapshot)))]);
        assert_eq!(sample.visited_steps, 9);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
    }

    #[test]
    fn capacity_probe_injected_budget_and_independent_equal_items() {
        for count in [1, 5, 6, 1000] {
            let item = injected((0..count).map(|_| section(reserved("same", 256))).collect());
            let shells = size_of::<RolloutItem>() + item.title.capacity() + item.preview.capacity()
                + item.sections.capacity() * size_of::<InjectedContextSection>();
            let expected = shells
                + item.sections.iter().take(ROOTS).map(|section| section.text.capacity()).sum::<usize>();
            let limited_expected = shells
                + item.sections.iter().take(5).map(|section| section.text.capacity()).sum::<usize>();
            let items = vec![completed(item)];
            let sample = group_sample(&items);
            assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
            assert_eq!(sample.visited_steps, 6 + 2 * count.min(ROOTS));
            assert_eq!(sample.truncated, count > ROOTS);
            let limited = group_sample_with_roots(&items, ROOTS);
            assert_eq!(limited.sampled_subtree_capacity_bytes, limited_expected);
            assert_eq!(limited.visited_steps, (6 + 2 * count).min(16));
            assert_eq!(limited.truncated, count > 5);
        }
        let first = injected(vec![section(reserved("same", 512))]);
        let second = first.clone();
        let capacity = |item: &InjectedContextItem| {
            item.title.capacity() + item.preview.capacity()
                + item.sections.capacity() * size_of::<InjectedContextSection>()
                + item.sections[0].text.capacity()
        };
        let expected = capacity(&first) + capacity(&second);
        let mut sample = Sample::new::<RolloutItem>(0, 2, 2);
        sample.root(|walker| walker.rollout(&completed(first)));
        sample.root(|walker| walker.rollout(&completed(second)));
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert_eq!(sample.visited_steps, 12);
        assert!(!sample.truncated);
    }

    #[test]
    fn capacity_probe_context_optional_projection_and_prepared_starvation() {
        let mut snapshot = InitContextSnapshot::default();
        snapshot.prepared_display_item = Some(injected(vec![section(reserved("x", 4096))]));
        let prepared = snapshot.prepared_display_item.as_ref().unwrap();
        let expected = size_of::<RolloutItem>()
            + prepared.title.capacity() + prepared.preview.capacity()
            + prepared.sections.capacity() * size_of::<InjectedContextSection>()
            + prepared.sections[0].text.capacity();
        let sample = group_sample(&vec![RolloutItem::TurnContext(test_context(Some(snapshot)))]);
        assert_eq!(sample.visited_steps, 10);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(!sample.truncated);

        let mut context = test_context(Some(self::snapshot()));
        context.user_instructions = Some(String::new());
        context.developer_instructions = Some(String::new());
        let snapshot = context.init_context_snapshot.as_mut().unwrap();
        let prepared = snapshot.prepared_display_item.as_mut().unwrap();
        prepared.sections = (0..3).map(|_| section(reserved("x", 1024))).collect();
        let expected = size_of::<RolloutItem>() + snapshot_backings(snapshot)
            + snapshot.prepared_display_item.as_ref().unwrap().title.capacity()
            + snapshot.prepared_display_item.as_ref().unwrap().preview.capacity()
            + snapshot.prepared_display_item.as_ref().unwrap().sections[..2].iter()
                .map(|section| section.text.capacity()).sum::<usize>();
        let sample = group_sample_with_roots(&vec![RolloutItem::TurnContext(context)], ROOTS);
        assert_eq!(sample.visited_steps, 16);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(sample.truncated);

        let mut context = test_context(None);
        context.final_output_json_schema = Some(serde_json::json!({"PRIVATE": "x".repeat(65536)}));
        let sample = group_sample(&vec![RolloutItem::TurnContext(context)]);
        assert_eq!(sample.visited_steps, 3);
        assert_eq!(sample.sampled_subtree_capacity_bytes, size_of::<RolloutItem>());
        assert!(!sample.truncated);
        assert!(sample.unsupported_seen > 0);
    }

    /// New snapshots persist an envelope with no section copy, so the probe must
    /// count only the prepared payload and must not index an empty Vec.
    #[test]
    fn capacity_probe_empty_assembly_matches_prepared_only() {
        let mut snapshot = InitContextSnapshot::default();
        snapshot.prepared_display_item = Some(injected(vec![section(reserved("x", 4096))]));
        let prepared = snapshot.prepared_display_item.as_ref().unwrap();
        snapshot.assembly = Some(protocol::protocol::InjectedContextEnvelope {
            id: prepared.id.clone(),
            injection_reason: prepared.injection_reason.clone(),
            sections: Vec::new(),
        });

        let expected = size_of::<RolloutItem>()
            + prepared.title.capacity()
            + prepared.preview.capacity()
            + prepared.sections.capacity() * size_of::<InjectedContextSection>()
            + sampled_section_text_bytes(&prepared.sections);
        let sample = group_sample(&vec![RolloutItem::TurnContext(test_context(Some(snapshot)))]);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(!sample.truncated);
        // The empty envelope still contributes its Vec backing slot (capacity 0)
        // and metadata is reported as unsupported, exactly as before.
        assert!(sample.unsupported_seen > 0);
    }

    #[test]
    fn capacity_probe_structured_unknown_and_checkpoint_prefix_exhaustion() {
        use protocol::protocol::InitContextStructured;
        let mut item = injected(vec![section("PRIVATE-TEXT".into())]);
        // Keep the same stored text/Vec allocations when comparing before/after.
        let mut sample = Sample::new::<RolloutItem>(0, 1, 1);
        sample.root(|walker| walker.injected(&item));
        item.sections[0].structured = Some(InitContextStructured::Tools {
            tools: vec![protocol::protocol::InitContextToolFact {
                namespace: None, name: Some("PRIVATE-TOOL".into()), description: None,
                audit_json: serde_json::json!({"PRIVATE-JSON": "x".repeat(1024 * 1024)}),
                input_schema: protocol::protocol::InitContextToolInputSchema::Unavailable,
            }],
        });
        let mut after = Sample::new::<RolloutItem>(0, 1, 1);
        after.root(|walker| walker.injected(&item));
        assert_eq!(sample.sampled_subtree_capacity_bytes, after.sampled_subtree_capacity_bytes);
        assert_eq!(sample.visited_steps, after.visited_steps);
        assert_eq!(after.unsupported_seen, sample.unsupported_seen + 1);
        assert!(sample.unsupported_seen > 0);
        item.sections[0].structured = Some(InitContextStructured::Apps(
            protocol::protocol::InitContextAppsFact { available: true }));
        let mut other = Sample::new::<RolloutItem>(0, 1, 1);
        other.root(|walker| walker.injected(&item));
        assert_eq!(after.sampled_subtree_capacity_bytes, other.sampled_subtree_capacity_bytes);
        assert_eq!(after.visited_steps, other.visited_steps);

        let compact = RolloutItem::Compacted(CompactedItem {
            message: String::new(),
            replacement_history: Some((0..100).map(|_| message("x".into())).collect()),
            visible_replacement_history_len: None,
        });
        let suffix = vec![RolloutItem::TurnContext(test_context(Some(snapshot())))];
        let mut prefix = Sample::new::<RolloutItem>(0, ROOTS, ROOTS);
        prefix.root(|walker| walker.rollout(&compact));
        let mut combined = Sample::new::<RolloutItem>(0, ROOTS, ROOTS);
        combined.root(|walker| {
            walker.rollout(&compact);
            walker.vector(&suffix, Walker::rollout);
        });
        assert_eq!(combined.sampled_subtree_capacity_bytes, prefix.sampled_subtree_capacity_bytes);
        assert_eq!(combined.visited_steps, 16);
        assert!(combined.truncated);
    }

    #[test]
    fn capacity_probe_adaptive_root_partition_and_admission_guards() {
        for selected in 1..=ROOTS {
            let mut sample = Sample::new::<ResponseItem>(1, selected, selected);
            for slot in 0..selected {
                let before = sample.visited_steps;
                sample.root(|walker| while walker.step() {});
                assert_eq!(sample.visited_steps - before,
                    STEPS / selected + usize::from(slot < STEPS % selected));
            }
            assert_eq!(sample.visited_steps, STEPS);
            assert_eq!(sample.roots_examined, selected);
            sample.root(|_| panic!("excess root must not execute"));
            assert_eq!(sample.roots_examined, selected);
            assert_eq!(sample.visited_steps, STEPS);
        }
        for invalid in [0, ROOTS + 1] {
            let mut sample = Sample::new::<ResponseItem>(1, 0, 0);
            sample.roots_selected = invalid;
            sample.root(|_| panic!("invalid root admission"));
            assert_eq!(sample.roots_examined, 0);
            assert_eq!(sample.visited_steps, 0);
            assert_eq!(sample.sampled_subtree_capacity_bytes, 0);
        }
        // A shallow root does not donate unused budget to later roots.
        let mut sample = Sample::new::<ResponseItem>(1, 3, 3);
        sample.root(|_| {});
        assert_eq!(sample.visited_steps, 1);
        sample.root(|walker| while walker.step() {});
        assert_eq!(sample.visited_steps, 86); // 1 + second lane85
        sample.root(|walker| while walker.step() {});
        assert_eq!(sample.visited_steps, 171);
    }

    #[test]
    fn capacity_probe_adaptive_small_model_roots() {
        for count in [1, 2, 3, 15, 16] {
            let items = (0..count).map(|_| ResponseItem::Message {
                id: None, role: "assistant".into(),
                content: (0..16).map(|_| ContentItem::OutputText { text: reserved("x", 256) }).collect(),
                phase: None,
            }).collect::<Vec<_>>();
            let sample = Sample::model(&items, items.capacity());
            let mut steps = 0;
            let mut bytes = 0;
            for (slot, item) in items.iter().enumerate() {
                let lane = STEPS / count + usize::from(slot < STEPS % count);
                steps += lane.min(34); // scheduling + content Vec +16 edges/Strings
                let ResponseItem::Message { content, .. } = item else { unreachable!() };
                bytes += content.capacity() * size_of::<ContentItem>();
                for item in content.iter().take(((lane - 2) / 2).min(16)) {
                    let ContentItem::OutputText { text } = item else { unreachable!() };
                    bytes += text.capacity();
                }
            }
            assert_eq!(sample.visited_steps, steps);
            assert_eq!(sample.sampled_subtree_capacity_bytes, bytes);
            assert_eq!(sample.roots_examined, count);
            assert_eq!(sample.truncated, count >= 15);
            assert!(sample.visited_steps <= STEPS);
        }
    }

    #[test]
    fn capacity_probe_adaptive_group_coverage_and_deep_prefix_control() {
        use crate::session::display_history::DisplayRolloutItems;
        let items = (0..16).map(|_| RolloutItem::ResponseItem(message(reserved("x", 4096))))
            .collect::<Vec<_>>();
        let mut expected = items.capacity() * size_of::<RolloutItem>();
        for item in &items {
            let RolloutItem::ResponseItem(ResponseItem::Message { content, .. }) = item else { unreachable!() };
            let ContentItem::OutputText { text } = &content[0] else { unreachable!() };
            expected += content.capacity() * size_of::<ContentItem>() + text.capacity();
        }
        let display = DisplayRolloutItems::from(items);
        let sample = display.measure_capacity();
        assert_eq!(sample.roots_selected, 1);
        assert_eq!(sample.roots_examined, 1);
        assert_eq!(sample.visited_steps, 66);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(!sample.truncated);

        let replacement = (0..16).map(|_| ResponseItem::Message {
            id: None, role: "assistant".into(),
            content: (0..16).map(|_| ContentItem::OutputText { text: reserved("x", 256) }).collect(),
            phase: None,
        }).collect::<Vec<_>>();
        let mut nested_expected = replacement.capacity() * size_of::<ResponseItem>();
        for (slot, item) in replacement.iter().take(8).enumerate() {
            let ResponseItem::Message { content, .. } = item else { unreachable!() };
            nested_expected += content.capacity() * size_of::<ContentItem>();
            for item in content.iter().take(if slot < 7 { 16 } else { 5 }) {
                let ContentItem::OutputText { text } = item else { unreachable!() };
                nested_expected += text.capacity();
            }
        }
        let items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: String::new(), replacement_history: Some(replacement),
                visible_replacement_history_len: None,
            }),
            RolloutItem::ResponseItem(message(reserved("suffix", 8192))),
        ];
        let expected = items.capacity() * size_of::<RolloutItem>() + nested_expected;
        let display = DisplayRolloutItems::from(items);
        let sample = display.measure_capacity();
        assert_eq!(sample.visited_steps, 256);
        assert_eq!(sample.sampled_subtree_capacity_bytes, expected);
        assert!(sample.truncated); // later suffix still hidden, no Group fairness claim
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
        let (other_session, _) = crate::session::tests::make_session_and_context().await;
        let owner = session.thread_id().to_string();
        let other_owner = other_session.thread_id().to_string();
        assert_ne!(owner, other_owner);
        other_session.state.lock().await.history.replace(vec![
            message("PRIVATE-OTHER-BODY".into()); 4
        ]);
        other_session.replace_display_rollout_items(vec![
            RolloutItem::ResponseItem(message("PRIVATE-OTHER-DISPLAY".into())),
        ]).await;
        {
            let mut state = session.state.lock().await;
            state.history.replace(vec![message("PRIVATE-BODY".into())]);
        }
        let mut private_context = test_context(Some(snapshot()));
        private_context.user_instructions = Some("PRIVATE-USER-INSTRUCTIONS".into());
        private_context.developer_instructions = Some("PRIVATE-DEVELOPER-INSTRUCTIONS".into());
        session.replace_display_rollout_items(vec![
            completed(injected(vec![section("PRIVATE-SECTION-TEXT".into())])),
            RolloutItem::TurnContext(private_context),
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
            span.in_scope(|| {
                model_sample(&mut attempted, &history).unwrap().emit(session.thread_id());
            });
        }
        session.live_display_snapshot().instrument(span.clone()).await;
        other_session.live_display_snapshot().instrument(span.clone()).await;
        assert!(session.state.lock().await.capacity_sample_attempted);
        // The second read must not emit again for the same owners.
        session.live_display_snapshot().await;
        layer.flush().await;
        drop(guard);
        let rows = runtime.query_logs(&state::LogQuery { limit: Some(100), ..Default::default() }).await.unwrap();
        let samples = rows.iter().filter(|row| row.target == "codex_otel.trace_safe.payload_capacity").collect::<Vec<_>>();
        assert_eq!(samples.len(), 5);
        let mut ownership = std::collections::BTreeMap::new();
        for row in samples {
            let row_owner = row.thread_id.as_deref().unwrap();
            assert!(row_owner == owner || row_owner == other_owner);
            // query_logs projects the complete persisted feedback_log_body AS message.
            let text = row.message.as_deref().unwrap();
            assert!(!text.contains("PRIVATE"));
            assert!(text.contains("event=\"payload_capacity_sample\""));
            assert!(text.contains("schema=1"));
            let owner_field = format!("thread_id={row_owner}");
            assert_eq!(text.matches(&owner_field).count(), 1);
            assert!(!text.contains(if row_owner == owner {
                &other_owner
            } else {
                &owner
            }));
            // The only string exceptions are the fixed event and exact real owner.
            let values = text.replace("event=\"payload_capacity_sample\"", "")
                .replace(&owner_field, "");
            let mut numbers = std::collections::BTreeMap::new();
            for field in values.split_whitespace() {
                let (key, value) = field.split_once('=').unwrap();
                assert!(value.bytes().all(|byte| byte.is_ascii_digit()), "{field}");
                numbers.insert(key, value.parse::<usize>().unwrap());
            }
            *ownership.entry((
                row_owner.to_string(), numbers["owner_kind"], numbers["root_population"],
            )).or_insert(0) += 1;
        }
        assert_eq!(ownership, std::collections::BTreeMap::from([
            ((owner.clone(), 1, 1), 2),
            // Consecutive rollout items share one display Group::Items root.
            ((owner, 0, 1), 1),
            ((other_owner.clone(), 1, 4), 1),
            ((other_owner, 0, 1), 1),
        ]));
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
        let case = std::env::var("MORPHEUS_CAPACITY_MEASURE_CASE").expect("explicit fixture");
        assert!(matches!(case.as_str(), "messages" | "compacted"));
        let mut measurements = Vec::new();
        for round in 0..10 {
            // Prepare owners outside the measurement; each pair uses the same
            // Session, raw history, display history and sink in both modes.
            let (session, _) = crate::session::tests::make_session_and_context().await;
            // Both versions use these exact fixtures, built outside the timer.
            // Model n=16 keeps its old per-root allowance in both versions.
            let model_items = (0..16).map(|_| message(reserved("x", 4096))).collect();
            session.state.lock().await.history.replace(model_items);
            let model_capacities = {
                let state = session.state.lock().await;
                let mut capacities = vec![state.history.raw_items_capacity() * size_of::<ResponseItem>()];
                for item in state.history.raw_items() {
                    let ResponseItem::Message { content, .. } = item else { unreachable!() };
                    capacities.push(content.capacity() * size_of::<ContentItem>());
                    let ContentItem::OutputText { text } = &content[0] else { unreachable!() };
                    capacities.push(text.capacity());
                }
                capacities
            };
            let display_items: Vec<RolloutItem> = if case == "messages" {
                (0..16).map(|_| RolloutItem::ResponseItem(message(reserved("x", 4096)))).collect()
            } else {
                vec![
                    RolloutItem::Compacted(CompactedItem {
                        message: String::new(),
                        replacement_history: Some((0..16).map(|_| ResponseItem::Message {
                            id: None, role: "assistant".into(),
                            content: (0..16).map(|_| ContentItem::OutputText {
                                text: reserved("x", 256),
                            }).collect(),
                            phase: None,
                        }).collect()),
                        visible_replacement_history_len: None,
                    }),
                    RolloutItem::ResponseItem(message(reserved("suffix", 8192))),
                ]
            };
            let fixture_json = serde_json::to_string(&display_items).unwrap();
            let display_items_capacity = display_items.capacity() * size_of::<RolloutItem>();
            session.replace_display_rollout_items(display_items).await;
            let (coverage, fixture_capacities) = {
                let items = session.display_rollout_items.lock().await;
                let coverage = items.measure_capacity();
                // Inspect only these synthetic fixture owners, outside timer.
                let mut capacities = vec![coverage.top_level_vec_capacity_bytes, display_items_capacity];
                capacities.extend_from_slice(&model_capacities);
                for item in items.stored_items() {
                    match item {
                        RolloutItem::ResponseItem(ResponseItem::Message { content, .. }) => {
                            capacities.push(content.capacity() * size_of::<ContentItem>());
                            for item in content {
                                if let ContentItem::OutputText { text } = item {
                                    capacities.push(text.capacity());
                                }
                            }
                        }
                        RolloutItem::Compacted(item) => {
                            capacities.push(item.message.capacity());
                            let replacement = item.replacement_history.as_ref().unwrap();
                            capacities.push(replacement.capacity() * size_of::<ResponseItem>());
                            for item in replacement {
                                let ResponseItem::Message { content, .. } = item else { unreachable!() };
                                capacities.push(content.capacity() * size_of::<ContentItem>());
                                for item in content {
                                    let ContentItem::OutputText { text } = item else { unreachable!() };
                                    capacities.push(text.capacity());
                                }
                            }
                        }
                        _ => unreachable!(),
                    }
                }
                (serde_json::json!({
                    "root_population": coverage.root_population,
                    "roots_selected": coverage.roots_selected,
                    "roots_examined": coverage.roots_examined,
                    "visited_steps": coverage.visited_steps,
                    "sampled_subtree_capacity_bytes": coverage.sampled_subtree_capacity_bytes,
                    "truncated": coverage.truncated,
                    "overflow": coverage.overflow,
                }), capacities)
            };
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
                assert_eq!(snapshot.items.len(), if case == "messages" { 16 } else { 2 });
                measurements.push(serde_json::json!({
                    "round": round, "enabled": enabled,
                    "elapsed_ns_including_snapshot_emit_and_sqlite_flush": elapsed_ns,
                    "coverage": coverage,
                    "fixture_capacities": fixture_capacities,
                    "fixture_json": fixture_json,
                }));
            }
        }
        let output = std::env::var_os("MORPHEUS_CAPACITY_MEASURE_OUT").expect("explicit report path");
        std::fs::write(output, serde_json::to_vec_pretty(&serde_json::json!({
            "fixture": case,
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
