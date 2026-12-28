//! Live display ownership. Checkpoint post responses borrow their identical
//! replacement sequence until a caller requests a complete owned snapshot.
use protocol::models::ResponseItem;
use protocol::protocol::RolloutItem;
use protocol::items::{InjectedContextItem, InjectedContextKind, TurnItem};
use protocol::protocol::{EventMsg, InitContextSnapshot, InjectedContextEnvelope, TurnContextItem};
use protocol::protocol::SessionConfiguredEvent;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;

use super::next_display_revision;

/// Prepared-display id of an item that durably owns the full section payload.
///
/// Only a non-empty `sections` counts: an identity-only record delegates its
/// payload to an earlier full record and must not be treated as the owner.
fn durable_full_prepared_id(item: &RolloutItem) -> Option<&str> {
    match item {
        RolloutItem::TurnContext(context) => context
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .filter(|prepared| !prepared.sections.is_empty())
            .map(|prepared| prepared.id.as_str()),
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) if !context.sections.is_empty() => {
                Some(context.id.as_str())
            }
            _ => None,
        },
        _ => None,
    }
}

/// Collect the prepared ids that durably own a full section payload across
/// `items`. Used to seed a display mirror built from already-slimmed clones.
pub(crate) fn durable_full_prepared_ids(items: &[RolloutItem]) -> HashSet<String> {
    items
        .iter()
        .filter_map(durable_full_prepared_id)
        .map(str::to_string)
        .collect()
}

fn injected_context(item: &RolloutItem) -> Option<&InjectedContextItem> {
    match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            TurnItem::InjectedContext(context) => Some(context),
            _ => None,
        },
        _ => None,
    }
}

fn can_project(snapshot: &InitContextSnapshot, canonical: &InjectedContextItem) -> bool {
    let (Some(prepared), Some(assembly)) =
        (&snapshot.prepared_display_item, &snapshot.assembly)
    else {
        return false;
    };
    // Empty payloads are also the result of projection. Never reinterpret their
    // remaining metadata as proof, or repeatedly compare already projected data.
    if prepared.sections.is_empty() || canonical.id.is_empty() {
        return false;
    }
    let reason = match &canonical.kind {
        Some(InjectedContextKind::Initialization) => "initialization",
        Some(InjectedContextKind::CompactionBoundary) => "compaction",
        _ => return false,
    };
    canonical.injection_reason.as_deref() == Some(reason)
        && prepared.id == canonical.id
        && assembly.id == prepared.id
        && assembly.injection_reason == prepared.injection_reason
        && prepared == canonical
        // New snapshots persist no assembly section copy; the prepared display
        // item is the single durable source of truth. Legacy snapshots still
        // carry a copy and must match exactly, so an empty assembly is accepted
        // only when the id and reason above already proved they describe the
        // same assembly.
        && (assembly.sections.is_empty() || assembly.sections == prepared.sections)
}

fn valid_batch_context(context: &InjectedContextItem) -> bool {
    context.sections.iter().enumerate().all(|(index, section)| {
            section.id.as_deref() == Some(format!("{}:{index}", context.id).as_str())
                && section.order == Some(index as u32)
                && (section.kind != "tools"
                    || super::events_history::canonical_tools_section_is_self_consistent(
                        &context.id, index, section,
                        if context.kind == Some(InjectedContextKind::CompactionBoundary) {
                            "compactionBoundary"
                        } else { "initialContext" },
                    ))
        })
        && context.sections.iter().filter(|section| section.kind == "tools").count() <= 1
}

fn clear_snapshot_payload(snapshot: &mut InitContextSnapshot) {
    snapshot.developer_sections = Vec::new();
    snapshot.contextual_user_sections = Vec::new();
    if let Some(prepared) = &mut snapshot.prepared_display_item {
        prepared.sections = Vec::new();
    }
    if let Some(assembly) = &mut snapshot.assembly {
        assembly.sections = Vec::new();
    }
}

fn project_owned(item: &mut RolloutItem, canonical: &InjectedContextItem) {
    if let RolloutItem::TurnContext(context) = item
        && context.turn_id.as_deref().is_some_and(|id| !id.is_empty())
        && let Some(snapshot) = &mut context.init_context_snapshot
        && can_project(snapshot, canonical)
    {
        clear_snapshot_payload(snapshot);
    }
}

// Operation-local evidence for an initially empty container. Appends to an
// existing container cannot prove the absence of older conflicting events from
// the new batch alone; those use the explicit canonical installation boundary.
fn batch_facts(items: &[RolloutItem]) -> HashMap<String, Option<&InjectedContextItem>> {
    let mut facts = HashMap::new();
    if items.iter().any(|item| matches!(item, RolloutItem::EventMsg(EventMsg::ItemRetracted(_)))) {
        return facts;
    }
    for item in items {
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item {
            let context = injected_context(item).filter(|context| valid_batch_context(context));
            facts.entry(event.item.id()).and_modify(|selected| {
                if *selected != context {
                    *selected = None;
                }
            }).or_insert(context);
        }
    }
    facts
}

fn batch_canonical<'a>(
    item: &RolloutItem,
    facts: &HashMap<String, Option<&'a InjectedContextItem>>,
) -> Option<&'a InjectedContextItem> {
    let RolloutItem::TurnContext(context) = item else { return None };
    if context.turn_id.as_deref().is_none_or(str::is_empty) { return None; }
    let snapshot = context.init_context_snapshot.as_ref()?;
    let prepared = snapshot.prepared_display_item.as_ref()?;
    let canonical = facts.get(prepared.id.as_str()).copied().flatten()?;
    can_project(snapshot, canonical).then_some(canonical)
}

/// Cheap pre-check for the cold-batch display projection in [`extend`].
///
/// `batch_facts`/`batch_canonical` only ever project a `TurnContext` whose
/// `init_context_snapshot` still carries its full `developer_sections`/
/// `contextual_user_sections` payload (`can_project` requires a non-empty
/// `prepared_display_item.sections`). A resumed rollout is slimmed by
/// `clone_resumed_display_items` *before* it reaches the display mirror, so its
/// `TurnContext`s can never be projected. Skipping the scan there removes a
/// full `batch_facts` pass (~90ms on a 9305-item/52MB rollout) with no change in
/// output: when no item can project, the loop below is a no-op and the items
/// are appended as-is either way.
fn items_need_display_projection(items: &[RolloutItem]) -> bool {
    items.iter().any(|item| match item {
        RolloutItem::TurnContext(context) => context
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .is_some_and(|prepared| !prepared.sections.is_empty()),
        _ => false,
    })
}

/// Usage/token notifications are persisted in the display mirror for replay and
/// snapshot consumers, but they never project into a turn item. A batch made
/// only of these notifications must not invalidate the turn projection cache.
fn is_turn_projection_neutral(item: &RolloutItem) -> bool {
    matches!(
        item,
        RolloutItem::EventMsg(EventMsg::TokenCount(_) | EventMsg::ThreadContextUsageUpdated(_))
    )
}

/// The pre-guard cold-batch projection body, kept for the parity test so it can
/// prove the `items_need_display_projection` skip is output-identical.
#[cfg(test)]
fn project_cold_batch_unconditional(items: &mut [RolloutItem]) {
    let facts = batch_facts(items);
    let project = items
        .iter()
        .map(|item| batch_canonical(item, &facts).is_some())
        .collect::<Vec<_>>();
    for (item, project) in items.iter_mut().zip(project) {
        if project && let RolloutItem::TurnContext(context) = item {
            clear_snapshot_payload(context.init_context_snapshot.as_mut().expect("proved snapshot"));
        }
    }
}

fn clone_projected_context(context: &TurnContextItem) -> TurnContextItem {
    let snapshot = context.init_context_snapshot.as_ref().expect("proved snapshot");
    let prepared = snapshot.prepared_display_item.as_ref().expect("proved prepared");
    let assembly = snapshot.assembly.as_ref().expect("proved assembly");
    TurnContextItem {
        turn_id: context.turn_id.clone(),
        trace_id: context.trace_id.clone(),
        cwd: context.cwd.clone(),
        current_date: context.current_date.clone(),
        timezone: context.timezone.clone(),
        approval_policy: context.approval_policy.clone(),
        sandbox_policy: context.sandbox_policy.clone(),
        permission_profile: context.permission_profile.clone(),
        network: context.network.clone(),
        file_system_sandbox_policy: context.file_system_sandbox_policy.clone(),
        model: context.model.clone(),
        personality: context.personality.clone(),
        collaboration_mode: context.collaboration_mode.clone(),
        effort: context.effort.clone(),
        summary: context.summary,
        user_instructions: context.user_instructions.clone(),
        developer_instructions: context.developer_instructions.clone(),
        init_context_snapshot: Some(InitContextSnapshot {
            prepared_display_item: Some(InjectedContextItem {
                id: prepared.id.clone(),
                kind: prepared.kind.clone(),
                injection_reason: prepared.injection_reason.clone(),
                title: prepared.title.clone(),
                preview: prepared.preview.clone(),
                sections: Vec::new(),
            }),
            assembly: Some(InjectedContextEnvelope {
                id: assembly.id.clone(),
                injection_reason: assembly.injection_reason.clone(),
                sections: Vec::new(),
            }),
            ..Default::default()
        }),
        final_output_json_schema: context.final_output_json_schema.clone(),
        truncation_policy: context.truncation_policy,
    }
}

/// Drop the display-irrelevant `init_context_snapshot` payload from a
/// `TurnContext` owned by the display store.
///
/// For modern snapshots the display only reads `turn_id`, `prepared_display_
/// item.{id, kind}` and `assembly.id`; the ~1MB `prepared_display_item.sections`
/// payload is never read from the live display copy. Resumed rollouts carry one
/// such snapshot per turn (99% of the file on long sessions), so retaining them
/// verbatim multiplies peak RSS by the turn count for no observable display
/// benefit.
///
/// This only trims the in-memory display copy; the durable rollout and the
/// runtime reconstruction keep the full snapshot. It reuses the same
/// `clear_snapshot_payload` projection that `clone_projected_context` applies.
/// `can_project` already rejects snapshots whose `prepared_display_item.sections`
/// are empty, so clearing them here matches the projected display shape and
/// leaves rendering unchanged.
///
/// Legacy text-only snapshots (`prepared_display_item: None` with non-empty
/// `developer_sections`/`contextual_user_sections`) are left untouched: the
/// live display upgrades them via `legacy_init_context_needs_upgrade`, which
/// keys off those text sections. They carry only small text, not the ~1MB
/// `prepared_display_item.sections` payload this targets.
pub(crate) fn slim_turn_context_payload(item: &mut RolloutItem) {
    let RolloutItem::TurnContext(context) = item else {
        return;
    };
    let Some(snapshot) = context.init_context_snapshot.as_mut() else {
        return;
    };
    if snapshot.prepared_display_item.is_none() {
        return;
    }
    clear_snapshot_payload(snapshot);
}

/// Clone a resumed rollout for the display store, dropping the per-turn
/// `init_context_snapshot` payload that the display never reads.
///
/// Long resumed sessions carry one ~1MB snapshot per `TurnContext` (99% of the
/// file in the measured 132MB session), so a verbatim clone multiplies peak RSS
/// by the turn count. The display projection only consumes `turn_id`,
/// `prepared_display_item.{id, kind}` and `assembly.id`, all of which
/// `clear_snapshot_payload` preserves. The durable rollout and the runtime
/// reconstruction keep the full snapshot because they read `history` directly.
pub(crate) fn clone_resumed_display_items(items: &[RolloutItem]) -> Vec<RolloutItem> {
    items
        .iter()
        .map(clone_resumed_display_item)
        .collect()
}

/// Clone one resumed rollout item for the display store, building the slimmed
/// `TurnContext` directly instead of cloning then clearing.
///
/// `slim_turn_context_payload` keeps the display-visible identity
/// (`prepared_display_item.{id, kind, injection_reason, title, preview}`,
/// `assembly.{id, injection_reason}`) and drops the section payload. Doing that
/// as a post-clone mutation first deep-copies the full ~1MB `sections` Vec and
/// then drops it. For the common modern snapshot this builds the slim shape up
/// front so the section payload is never copied. Every other case (non-
/// `TurnContext`, missing snapshot, or a legacy snapshot with no
/// `prepared_display_item`) falls back to the plain clone + slim, preserving the
/// exact prior output.
fn clone_resumed_display_item(item: &RolloutItem) -> RolloutItem {
    let RolloutItem::TurnContext(context) = item else {
        return item.clone();
    };
    let Some(snapshot) = context.init_context_snapshot.as_ref() else {
        return item.clone();
    };
    // `slim_turn_context_payload` leaves a snapshot without a
    // `prepared_display_item` completely untouched; keep that early-return
    // semantics byte-for-byte.
    let Some(prepared) = snapshot.prepared_display_item.as_ref() else {
        return item.clone();
    };
    RolloutItem::TurnContext(TurnContextItem {
        turn_id: context.turn_id.clone(),
        trace_id: context.trace_id.clone(),
        cwd: context.cwd.clone(),
        current_date: context.current_date.clone(),
        timezone: context.timezone.clone(),
        approval_policy: context.approval_policy.clone(),
        sandbox_policy: context.sandbox_policy.clone(),
        permission_profile: context.permission_profile.clone(),
        network: context.network.clone(),
        file_system_sandbox_policy: context.file_system_sandbox_policy.clone(),
        model: context.model.clone(),
        personality: context.personality.clone(),
        collaboration_mode: context.collaboration_mode.clone(),
        effort: context.effort.clone(),
        summary: context.summary,
        user_instructions: context.user_instructions.clone(),
        developer_instructions: context.developer_instructions.clone(),
        init_context_snapshot: Some(InitContextSnapshot {
            developer_sections: Vec::new(),
            contextual_user_sections: Vec::new(),
            prepared_display_item: Some(InjectedContextItem {
                id: prepared.id.clone(),
                kind: prepared.kind.clone(),
                injection_reason: prepared.injection_reason.clone(),
                title: prepared.title.clone(),
                preview: prepared.preview.clone(),
                sections: Vec::new(),
            }),
            assembly: snapshot.assembly.as_ref().map(|assembly| InjectedContextEnvelope {
                id: assembly.id.clone(),
                injection_reason: assembly.injection_reason.clone(),
                sections: Vec::new(),
            }),
        }),
        final_output_json_schema: context.final_output_json_schema.clone(),
        truncation_policy: context.truncation_policy,
    })
}

fn clone_for_display(item: &RolloutItem) -> RolloutItem {
    let RolloutItem::EventMsg(EventMsg::SessionConfigured(event)) = item else {
        return item.clone();
    };
    // The live display uses the top-level rollout events for history. Keep the
    // configured row and its metadata without duplicating the replay payload.
    RolloutItem::EventMsg(EventMsg::SessionConfigured(SessionConfiguredEvent {
        session_id: event.session_id,
        thread_id: event.thread_id,
        forked_from_id: event.forked_from_id,
        thread_source: event.thread_source,
        thread_name: event.thread_name.clone(),
        model: event.model.clone(),
        model_provider_id: event.model_provider_id.clone(),
        service_tier: event.service_tier.clone(),
        approval_policy: event.approval_policy,
        approvals_reviewer: event.approvals_reviewer,
        permission_profile: event.permission_profile.clone(),
        active_permission_profile: event.active_permission_profile.clone(),
        cwd: event.cwd.clone(),
        reasoning_effort: event.reasoning_effort.clone(),
        initial_messages: None,
        network_proxy: event.network_proxy.clone(),
        rollout_path: event.rollout_path.clone(),
    }))
}

fn clone_batch_item(
    item: &RolloutItem,
    facts: &HashMap<String, Option<&InjectedContextItem>>,
) -> RolloutItem {
    if batch_canonical(item, facts).is_some()
        && let RolloutItem::TurnContext(context) = item
    {
        RolloutItem::TurnContext(clone_projected_context(context))
    } else {
        item.clone()
    }
}

pub(crate) struct DisplayRolloutItems {
    groups: Vec<Group>,
    /// Monotonic counter bumped on every mutation that can change the projected
    /// turn sequence.
    ///
    /// Readers that project the whole sequence (e.g. `thread/read` turn
    /// projection) cache their result against this value. It must therefore be
    /// bumped by every method that can change projected turns, including
    /// in-place payload rewrites that keep the item count and the `Arc`
    /// identity unchanged. Appending only usage/token notifications leaves the
    /// projected turns unchanged and therefore keeps the revision stable.
    revision: u64,
    /// Prepared ids for which a full section payload was appended into this
    /// mirror during the current replay window.
    ///
    /// The stored `TurnContext` payloads are intentionally slimmed, so the
    /// mirror cannot answer "is a full record already durable?" by scanning.
    /// This set captures the durable fact at append time, before slimming, and
    /// is rebuilt from the full replay items when the mirror is replaced (cold
    /// resume and rollback).
    durable_full_prepared_ids: HashSet<String>,
    capacity_sample_attempted: bool,
    #[cfg(test)]
    full_materializations: std::cell::Cell<usize>,
    #[cfg(test)]
    local_materializations: usize,
}

impl Default for DisplayRolloutItems {
    fn default() -> Self {
        Self {
            groups: Vec::new(),
            // A fresh instance starts from a unique revision rather than 0 so
            // an empty display cannot collide with another Session's empty
            // display in the projection cache.
            revision: next_display_revision(),
            durable_full_prepared_ids: HashSet::new(),
            capacity_sample_attempted: false,
            #[cfg(test)]
            full_materializations: std::cell::Cell::new(0),
            #[cfg(test)]
            local_materializations: 0,
        }
    }
}

impl DisplayRolloutItems {
    /// Value that changes whenever the visible item sequence changes.
    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// Advance the revision. Call after any mutation of the visible sequence.
    fn bump_revision(&mut self) {
        self.revision = next_display_revision();
    }

    /// Whether an earlier durable record in this replay window already owns the
    /// full section payload for `prepared_id`.
    pub(crate) fn has_durable_full_prepared(&self, prepared_id: &str) -> bool {
        self.durable_full_prepared_ids.contains(prepared_id)
    }

    fn record_durable_full_prepared_ids(&mut self, items: &[RolloutItem]) {
        for item in items {
            if let Some(prepared_id) = durable_full_prepared_id(item) {
                self.durable_full_prepared_ids.insert(prepared_id.to_string());
            }
        }
    }

    /// Seed the full-record index from items that were slimmed before being
    /// handed to this mirror (cold resume keeps the durable full copies in
    /// `history` while the display clone drops them).
    pub(super) fn seed_durable_full_prepared(&mut self, prepared_ids: HashSet<String>) {
        self.durable_full_prepared_ids.extend(prepared_ids);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::{
        ThreadContextUsage, ThreadContextUsageCategoryBreakdown,
        ThreadContextUsageLoadedSkills, ThreadContextUsageToolBreakdown,
        ThreadContextUsageUpdatedEvent, TokenCountEvent, TokenUsageInfo,
    };

    #[test]
    fn borrowed_display_append_preserves_order_and_only_omits_configured_replay() {
        let configured = configured_event();
        let ordinary = rollback_item(1);
        let mut expected = serde_json::to_value(&configured).unwrap();
        assert!(expected.as_object_mut().unwrap().remove("initial_messages").is_some());
        let input = [RolloutItem::EventMsg(configured), ordinary.clone()];
        let ordinary_wire = serde_json::to_value([&ordinary]).unwrap();
        for preseed in [false, true] {
            let mut display = DisplayRolloutItems::default();
            if preseed {
                display.extend(vec![ordinary.clone()]);
            }
            display.extend_from_slice(&input);
            let snapshot = display.to_vec();
            let index = usize::from(preseed);
            assert_eq!(snapshot.len(), index + 2);
            if preseed {
                assert_eq!(serde_json::to_value(&snapshot[..1]).unwrap(), ordinary_wire);
            }
            let RolloutItem::EventMsg(stored) = &snapshot[index] else {
                panic!("expected configured event");
            };
            assert_eq!(serde_json::to_value(stored).unwrap(), expected);
            assert_eq!(serde_json::to_value(&snapshot[index + 1..]).unwrap(), ordinary_wire);
        }
        assert!(matches!(
            &input[0],
            RolloutItem::EventMsg(EventMsg::SessionConfigured(event))
                if matches!(event.initial_messages.as_deref(),
                    Some([EventMsg::ThreadRolledBack(rollback)]) if rollback.num_turns == 2)
        ));
    }

    fn rollback_item(num_turns: u32) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
            protocol::protocol::ThreadRolledBackEvent { num_turns },
        ))
    }

    fn configured_event() -> EventMsg {
        let full = serde_json::json!({
            "type": "session_configured",
            "session_id": "67e55044-10b1-426f-9247-bb680e5fe0c7",
            "thread_id": "67e55044-10b1-426f-9247-bb680e5fe0c8",
            "forked_from_id": "67e55044-10b1-426f-9247-bb680e5fe0c9",
            "thread_name": "resumed",
            "model": "test-model",
            "model_provider_id": "test-provider",
            "approval_policy": "never",
            "permission_profile": protocol::models::PermissionProfile::read_only(),
            "cwd": std::env::current_dir().unwrap(),
            "initial_messages": [{"type": "thread_rolled_back", "num_turns": 2}],
        });
        serde_json::from_value(full).unwrap()
    }

    fn token_count_item(total_tokens: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            info: Some(TokenUsageInfo::full_context_window(total_tokens)),
            rate_limits: None,
            cache_usage: None,
        }))
    }

    fn context_usage_item(total_bytes: i64) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ThreadContextUsageUpdated(
            ThreadContextUsageUpdatedEvent {
                usage: ThreadContextUsage {
                    budget_tokens: None,
                    budget_context_window: None,
                    compact_trigger_tokens: None,
                    reasoning_bytes_known: None,
                    tools_metadata_source: None,
                    total_bytes,
                    budget_used_percent: None,
                    categories: ThreadContextUsageCategoryBreakdown {
                        compact: 0,
                        skills_metadata: 0,
                        concrete_skills: 0,
                        tools_metadata: 0,
                        tool_calls: 0,
                        user_messages: 0,
                        llm_messages: 0,
                        reasoning: 0,
                    },
                    loaded_skills: ThreadContextUsageLoadedSkills {
                        loaded_count: 0,
                        total_count: None,
                        skills: Vec::new(),
                    },
                    tool_breakdown: ThreadContextUsageToolBreakdown::default(),
                },
            },
        ))
    }

    fn usage_batch() -> Vec<RolloutItem> {
        vec![token_count_item(1_000), context_usage_item(2_048)]
    }

    #[test]
    #[expect(clippy::print_stdout, reason = "test emits bench/diagnostic timing output to stdout")]
    fn packed_resumed_prefix_uses_one_small_append_tail() {
        const COUNT: u32 = 19_996;
        let mut items = Vec::with_capacity(COUNT as usize);
        items.extend((0..COUNT).map(rollback_item));
        assert_eq!(items.capacity(), items.len());
        let mut display = DisplayRolloutItems::from_resumed(items);
        let before = display.container_capacity_bytes();
        let configured = RolloutItem::EventMsg(configured_event());
        display.extend_from_slice(&[configured]);
        let after_single = display.container_capacity_bytes();
        assert!(after_single <= before + 16 * std::mem::size_of::<RolloutItem>());
        for i in COUNT..COUNT + 32 {
            display.extend(vec![rollback_item(i)]);
        }
        let batch: Vec<_> = (COUNT + 32..COUNT + 64).map(rollback_item).collect();
        display.extend_from_slice(&batch);
        let after_batch = display.container_capacity_bytes();
        assert!(after_batch <= before + 256 * std::mem::size_of::<RolloutItem>());
        assert_eq!(display.groups.len(), 2);
        let snapshot = display.to_vec();
        assert!(matches!(&snapshot[COUNT as usize],
            RolloutItem::EventMsg(EventMsg::SessionConfigured(event))
                if event.initial_messages.is_none()));
        assert_eq!(snapshot.len(), COUNT as usize + 65);
        for (i, item) in snapshot.iter().filter(|item| !matches!(
            item, RolloutItem::EventMsg(EventMsg::SessionConfigured(_))
        )).enumerate() {
            assert!(matches!(item, RolloutItem::EventMsg(EventMsg::ThreadRolledBack(event))
                if event.num_turns as usize == i));
        }
        println!("packed resume capacity bytes: before={before} singleton={after_single} batch={after_batch}");
    }

    #[test]
    fn resumed_prefix_preserves_retain_insert_and_checkpoint_order() {
        let initial = vec![rollback_item(1), RolloutItem::ResponseItem(response("prefix"))];
        let mut display = DisplayRolloutItems::from_resumed(initial.clone());
        let mut reference = DisplayRolloutItems::from(initial);
        let checkpoint = checkpoint(Some(vec![response("post")]));
        for view in [&mut display, &mut reference] {
            view.extend(vec![rollback_item(2)]);
            view.insert(2, rollback_item(3));
            view.retain_events(|item| !matches!(item,
                RolloutItem::EventMsg(EventMsg::ThreadRolledBack(event)) if event.num_turns < 3));
            view.append_checkpoint(&checkpoint);
            view.insert(4, rollback_item(4));
            view.extend(vec![rollback_item(5)]);
        }
        assert_items(&display.to_vec(), &reference.to_vec());
        assert_eq!(display.materializations(), reference.materializations());
    }

    #[test]
    fn resumed_prefix_boundary_uses_tail_and_interior_insert_matches_plain_growth() {
        let packed = || (0..8).map(rollback_item).collect::<Vec<_>>();
        let mut boundary = DisplayRolloutItems::from_resumed(packed());
        let Group::ResumedPrefix(prefix) = &boundary.groups[0] else {
            panic!("resumed prefix")
        };
        let capacity = prefix.capacity();
        boundary.insert(8, rollback_item(9));
        boundary.insert(8, rollback_item(8));
        assert_items(&boundary.to_vec(), &(0..10).map(rollback_item).collect::<Vec<_>>());
        assert!(matches!(&boundary.groups[0], Group::ResumedPrefix(items) if items.capacity() == capacity));
        boundary.retain_events(|item| matches!(item, RolloutItem::EventMsg(
            EventMsg::ThreadRolledBack(event)) if event.num_turns >= 8));
        boundary.insert(0, rollback_item(7));
        assert_items(&boundary.to_vec(), &(7..10).map(rollback_item).collect::<Vec<_>>());
        assert!(matches!(&boundary.groups[0], Group::ResumedPrefix(items) if items.is_empty() && items.capacity() == capacity));

        let mut interior = DisplayRolloutItems::from_resumed(packed());
        let mut plain = DisplayRolloutItems::from(packed());
        // Canonical event installs use this same positional insertion API.
        for display in [&mut interior, &mut plain] {
            display.insert(3, rollback_item(9));
        }
        assert_eq!(interior.container_capacity_bytes(), plain.container_capacity_bytes());
        assert_items(&interior.to_vec(), &plain.to_vec());
    }

    async fn projection_fixture() -> (RolloutItem, RolloutItem) {
        let (_, turn) = crate::session::tests::make_session_and_context().await;
        let mut context = turn.to_turn_context_item();
        let tools = serde_json::json!([{
            "type": "function", "name": "large",
            "parameters": {"type": "object", "description": "schema ".repeat(4096)}
        }]);
        let prepared = InjectedContextItem {
            id: "canonical".into(),
            kind: Some(InjectedContextKind::Initialization),
            injection_reason: Some("initialization".into()),
            title: "Initialization".into(),
            preview: "Tools".into(),
            sections: vec![serde_json::from_value(serde_json::json!({
                "id": "canonical:0", "kind": "tools", "channel": "developer",
                "placement": "initialContext", "order": 0, "label": "Tools",
                "text": serde_json::to_string_pretty(&tools).unwrap(),
                "structured": {"type": "tools", "tools":
                    crate::session::events_history::tool_facts(tools.as_array().unwrap())}
            })).unwrap()],
        };
        context.init_context_snapshot = Some(InitContextSnapshot {
            developer_sections: vec!["developer payload".repeat(1024)],
            contextual_user_sections: vec!["contextual payload".repeat(1024)],
            prepared_display_item: Some(prepared.clone()),
            assembly: Some(InjectedContextEnvelope {
                id: prepared.id.clone(),
                injection_reason: prepared.injection_reason.clone(),
                sections: prepared.sections.clone(),
            }),
        });
        let event = RolloutItem::EventMsg(EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                thread_id: protocol::ThreadId::new(),
                turn_id: "initial-turn".into(),
                item: TurnItem::InjectedContext(prepared),
                completed_at_ms: 1,
            },
        ));
        (RolloutItem::TurnContext(context), event)
    }

    fn assert_projected(item: &RolloutItem) {
        let RolloutItem::TurnContext(context) = item else { panic!("context") };
        let snapshot = context.init_context_snapshot.as_ref().unwrap();
        assert_eq!(snapshot.developer_sections.capacity(), 0);
        assert_eq!(snapshot.contextual_user_sections.capacity(), 0);
        assert_eq!(snapshot.prepared_display_item.as_ref().unwrap().sections.capacity(), 0);
        assert_eq!(snapshot.assembly.as_ref().unwrap().sections.capacity(), 0);
        assert_eq!(snapshot.prepared_display_item.as_ref().unwrap().id, "canonical");
        assert_eq!(snapshot.assembly.as_ref().unwrap().id, "canonical");
    }

    #[tokio::test]
    async fn resumed_display_clone_drops_snapshot_payload_but_projects_identically() {
        // A resumed session carries one full `init_context_snapshot` per turn.
        // The display store only reads identity fields, so the resumed clone
        // drops the section payload while rendering must stay identical.
        let (context, event) = projection_fixture().await;
        let full = vec![context, event.clone()];

        let slim = clone_resumed_display_items(&full);
        let RolloutItem::TurnContext(slim_context) = &slim[0] else { panic!("context") };
        let slim_snapshot = slim_context.init_context_snapshot.as_ref().unwrap();
        assert!(slim_snapshot.developer_sections.is_empty());
        assert!(slim_snapshot.contextual_user_sections.is_empty());
        assert!(slim_snapshot.prepared_display_item.as_ref().unwrap().sections.is_empty());
        assert!(slim_snapshot.assembly.as_ref().unwrap().sections.is_empty());
        // Identity that projection depends on is preserved.
        assert_eq!(slim_snapshot.prepared_display_item.as_ref().unwrap().id, "canonical");
        assert_eq!(slim_snapshot.prepared_display_item.as_ref().unwrap().kind, full_turn_kind(&full));
        assert_eq!(slim_snapshot.assembly.as_ref().unwrap().id, "canonical");
        assert_eq!(
            serde_json::to_value(&slim[1]).unwrap(),
            serde_json::to_value(&event).unwrap(),
            "non-context items clone verbatim"
        );

        // The observable display projection is unchanged versus the full items.
        assert_eq!(
            serde_json::to_value(thread_history::build_turns_from_rollout_items(&full)).unwrap(),
            serde_json::to_value(thread_history::build_turns_from_rollout_items(&slim)).unwrap(),
        );
        // The display store's own end state is identical: for a canonical
        // context the full path clears the same payload via
        // `clone_projected_context`, so pre-slimming reaches the same bytes.
        assert_eq!(
            serde_json::to_value(DisplayRolloutItems::from_resumed(full).to_vec()).unwrap(),
            serde_json::to_value(DisplayRolloutItems::from_resumed(slim).to_vec()).unwrap(),
        );
    }

    fn full_turn_kind(items: &[RolloutItem]) -> Option<InjectedContextKind> {
        let RolloutItem::TurnContext(context) = &items[0] else { panic!("context") };
        context
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .and_then(|item| item.kind.clone())
    }

    /// Reference implementation of the pre-optimization clone path: clone
    /// verbatim, then clear the display payload in place. The slim clone must
    /// produce byte-identical output for every input.
    fn legacy_clone_resumed_display_items(items: &[RolloutItem]) -> Vec<RolloutItem> {
        items
            .iter()
            .map(|item| {
                let mut cloned = item.clone();
                slim_turn_context_payload(&mut cloned);
                cloned
            })
            .collect()
    }

    #[tokio::test]
    async fn slim_clone_is_byte_identical_to_legacy_clone_then_clear() {
        let (context, event) = projection_fixture().await;
        let full = vec![context, event];
        let slim = clone_resumed_display_items(&full);
        let legacy = legacy_clone_resumed_display_items(&full);
        assert_eq!(slim.len(), legacy.len());
        for (s, l) in slim.iter().zip(legacy.iter()) {
            assert_eq!(
                serde_json::to_vec(s).unwrap(),
                serde_json::to_vec(l).unwrap(),
                "slim clone must match legacy clone-then-clear byte for byte"
            );
        }
    }

    #[tokio::test]
    async fn slim_clone_preserves_snapshot_when_prepared_display_item_is_none() {
        // `slim_turn_context_payload` early-returns when there is no
        // `prepared_display_item`; a snapshot with non-empty
        // `developer_sections` must be preserved verbatim.
        let (context, _event) = projection_fixture().await;
        let RolloutItem::TurnContext(mut turn) = context else { panic!("context") };
        let snapshot = turn.init_context_snapshot.as_mut().unwrap();
        snapshot.prepared_display_item = None;
        snapshot.developer_sections = vec!["keep me".into(), "and me".into()];
        let full = vec![RolloutItem::TurnContext(turn)];
        let slim = clone_resumed_display_items(&full);
        let legacy = legacy_clone_resumed_display_items(&full);
        assert_eq!(
            serde_json::to_vec(&slim[0]).unwrap(),
            serde_json::to_vec(&legacy[0]).unwrap(),
            "prepared_display_item=None must clone verbatim"
        );
        let RolloutItem::TurnContext(slim_turn) = &slim[0] else { panic!("context") };
        let snapshot = slim_turn.init_context_snapshot.as_ref().unwrap();
        assert_eq!(snapshot.developer_sections, vec!["keep me".to_string(), "and me".to_string()]);
        assert!(snapshot.prepared_display_item.is_none());
    }

    #[tokio::test]
    async fn slim_clone_handles_missing_assembly() {
        // A snapshot with a prepared display item but no assembly must still
        // slim the section payload and keep `assembly: None`.
        let (context, _event) = projection_fixture().await;
        let RolloutItem::TurnContext(mut turn) = context else { panic!("context") };
        turn.init_context_snapshot.as_mut().unwrap().assembly = None;
        let full = vec![RolloutItem::TurnContext(turn)];
        let slim = clone_resumed_display_items(&full);
        let legacy = legacy_clone_resumed_display_items(&full);
        assert_eq!(
            serde_json::to_vec(&slim[0]).unwrap(),
            serde_json::to_vec(&legacy[0]).unwrap(),
            "assembly=None must match legacy clone-then-clear"
        );
        let RolloutItem::TurnContext(slim_turn) = &slim[0] else { panic!("context") };
        let snapshot = slim_turn.init_context_snapshot.as_ref().unwrap();
        assert!(snapshot.assembly.is_none());
        assert!(snapshot.prepared_display_item.as_ref().unwrap().sections.is_empty());
    }

    #[test]
    fn resumed_display_clone_preserves_legacy_text_only_snapshot() {
        // Legacy snapshots carry only text sections and are upgraded by the live
        // display via `legacy_init_context_needs_upgrade`. Slimming must not
        // clear them or the display would silently drop their InjectedContext
        // rows and effective init context.
        let mut context = TurnContextItem {
            turn_id: Some("legacy-turn".into()),
            trace_id: None,
            cwd: Default::default(),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "m".into(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: None,
            final_output_json_schema: None,
            truncation_policy: None,
        };
        context.init_context_snapshot = Some(InitContextSnapshot {
            developer_sections: vec!["legacy developer text".into()],
            contextual_user_sections: vec!["legacy contextual text".into()],
            prepared_display_item: None,
            assembly: None,
        });
        let legacy = RolloutItem::TurnContext(context);

        let slim = clone_resumed_display_items(std::slice::from_ref(&legacy));
        assert_eq!(
            serde_json::to_value(&slim[0]).unwrap(),
            serde_json::to_value(&legacy).unwrap(),
            "legacy text-only snapshots must be cloned verbatim"
        );
        assert!(
            crate::legacy_init_context::legacy_init_context_needs_upgrade(&[&slim[0]]),
            "the live display must still see the legacy upgrade signal"
        );
    }

    #[tokio::test]
    async fn runtime_append_slims_modern_snapshot_onto_resumed_prefix() {
        // The first runtime append after resume lands on a store whose only
        // group is `ResumedPrefix`; it must still drop the ~1MB payload.
        let (context, event) = projection_fixture().await;
        let mut display = DisplayRolloutItems::from_resumed(vec![event]);

        let mut appended = context;
        let RolloutItem::TurnContext(turn) = &mut appended else { panic!("context") };
        turn.turn_id = Some("runtime-turn".into());
        display.extend(vec![appended.clone()]);

        let stored = display
            .stored_items()
            .find(|item| matches!(item, RolloutItem::TurnContext(t) if t.turn_id.as_deref() == Some("runtime-turn")))
            .expect("appended turn context stored");
        let RolloutItem::TurnContext(stored_turn) = stored else { panic!("context") };
        let snapshot = stored_turn.init_context_snapshot.as_ref().unwrap();
        assert!(snapshot.prepared_display_item.as_ref().unwrap().sections.is_empty());
        assert!(snapshot.assembly.as_ref().unwrap().sections.is_empty());
        assert_eq!(snapshot.prepared_display_item.as_ref().unwrap().id, "canonical");
        // Runtime history (the input) is untouched by the display slim.
        let RolloutItem::TurnContext(original) = &appended else { panic!("context") };
        assert!(
            !original
                .init_context_snapshot
                .as_ref()
                .unwrap()
                .prepared_display_item
                .as_ref()
                .unwrap()
                .sections
                .is_empty(),
            "the caller's TurnContext must keep its payload"
        );
    }

    #[tokio::test]
    async fn runtime_append_preserves_legacy_text_only_snapshot() {
        let (context, event) = projection_fixture().await;
        let mut display = DisplayRolloutItems::from_resumed(vec![event]);

        let mut legacy_context = context;
        let RolloutItem::TurnContext(turn) = &mut legacy_context else { panic!("context") };
        turn.turn_id = Some("runtime-legacy".into());
        turn.init_context_snapshot = Some(InitContextSnapshot {
            developer_sections: vec!["legacy developer text".into()],
            contextual_user_sections: vec!["legacy contextual text".into()],
            prepared_display_item: None,
            assembly: None,
        });
        display.extend(vec![legacy_context.clone()]);

        let stored = display
            .stored_items()
            .find(|item| matches!(item, RolloutItem::TurnContext(t) if t.turn_id.as_deref() == Some("runtime-legacy")))
            .expect("appended legacy context stored");
        assert_eq!(
            serde_json::to_value(stored).unwrap(),
            serde_json::to_value(&legacy_context).unwrap(),
            "legacy text-only snapshots append verbatim"
        );
        assert!(crate::legacy_init_context::legacy_init_context_needs_upgrade(&[stored]));
    }

    #[tokio::test]
    async fn durable_full_index_survives_runtime_slim_and_ignores_identity_only() {
        // The regression: a full `TurnContext` is appended to a store that
        // already has groups, so `append_owned_items` slims its payload in the
        // same call. The durable-full index must still remember that this id
        // owns the payload, so the next ordinary turn persists identity only.
        let (context, event) = projection_fixture().await;
        let mut display = DisplayRolloutItems::from_resumed(vec![event]);

        // Append a full TurnContext under a fresh id onto the already-populated
        // store: its stored copy is slimmed, but the id must remain registered.
        let RolloutItem::TurnContext(mut full_turn) = context.clone() else { panic!("context") };
        full_turn.turn_id = Some("full-turn".into());
        full_turn.init_context_snapshot.as_mut().unwrap()
            .prepared_display_item.as_mut().unwrap().id = "append-full".into();
        display.extend(vec![RolloutItem::TurnContext(full_turn)]);
        let stored = display
            .stored_items()
            .find_map(|item| match item {
                RolloutItem::TurnContext(turn) if turn.turn_id.as_deref() == Some("full-turn") => Some(turn),
                _ => None,
            })
            .expect("appended turn stored");
        assert!(
            stored.init_context_snapshot.as_ref().unwrap()
                .prepared_display_item.as_ref().unwrap().sections.is_empty(),
            "the stored copy is slimmed"
        );
        assert!(
            display.has_durable_full_prepared("append-full"),
            "the durable-full index still remembers the appended full payload"
        );

        // An identity-only TurnContext under a fresh id never registers.
        let RolloutItem::TurnContext(mut identity_only) = context.clone() else { panic!("context") };
        identity_only.turn_id = Some("identity-only-turn".into());
        let snapshot = identity_only.init_context_snapshot.as_mut().unwrap();
        snapshot.prepared_display_item.as_mut().unwrap().id = "identity-only".into();
        snapshot.prepared_display_item.as_mut().unwrap().sections.clear();
        display.extend(vec![RolloutItem::TurnContext(identity_only)]);
        assert!(
            !display.has_durable_full_prepared("identity-only"),
            "identity-only records must not claim the full payload"
        );

        // A resumed prefix built from an already-slimmed clone loses the payload
        // from the stored copy; the seed is what restores the fact.
        let slim = clone_resumed_display_items(std::slice::from_ref(&context));
        let mut unseeded = DisplayRolloutItems::from_resumed(slim);
        assert!(
            !unseeded.has_durable_full_prepared("canonical"),
            "the slimmed clone alone cannot prove a durable full record"
        );
        unseeded.seed_durable_full_prepared(durable_full_prepared_ids(&[context]));
        assert!(
            unseeded.has_durable_full_prepared("canonical"),
            "seeding from the full history restores the durable fact"
        );
    }

    #[tokio::test]
    async fn replace_display_slims_modern_but_keeps_legacy() {
        // Rollback replaces the whole display from persisted history via
        // `replace_display_rollout_items`, which runs each owned item through
        // `slim_turn_context_payload`. Modern snapshots are trimmed; legacy
        // text-only snapshots stay verbatim so their display upgrade still fires.
        let (modern, _event) = projection_fixture().await;
        let mut legacy = modern.clone();
        let RolloutItem::TurnContext(turn) = &mut legacy else { panic!("context") };
        turn.turn_id = Some("legacy-replace".into());
        turn.init_context_snapshot = Some(InitContextSnapshot {
            developer_sections: vec!["legacy developer text".into()],
            contextual_user_sections: vec!["legacy contextual text".into()],
            prepared_display_item: None,
            assembly: None,
        });
        let mut items = vec![modern, legacy.clone()];
        for item in &mut items {
            slim_turn_context_payload(item);
        }
        let RolloutItem::TurnContext(modern_ctx) = &items[0] else { panic!("context") };
        assert!(
            modern_ctx
                .init_context_snapshot
                .as_ref()
                .unwrap()
                .prepared_display_item
                .as_ref()
                .unwrap()
                .sections
                .is_empty(),
            "modern snapshot is trimmed on replace"
        );
        assert_eq!(
            serde_json::to_value(&items[1]).unwrap(),
            serde_json::to_value(&legacy).unwrap(),
            "legacy text-only snapshot is preserved on replace"
        );
        assert!(crate::legacy_init_context::legacy_init_context_needs_upgrade(&[&items[1]]));
    }

    fn canonical_initialization_item() -> InjectedContextItem {
        InjectedContextItem {
            id: "canonical".into(),
            kind: Some(InjectedContextKind::Initialization),
            injection_reason: Some("initialization".into()),
            title: "Initialization".into(),
            preview: "Tools".into(),
            sections: vec![serde_json::from_value(serde_json::json!({
                "id": "canonical:0", "kind": "tools", "channel": "developer",
                "placement": "initialContext", "order": 0, "label": "Tools",
                "text": "[]"
            })).unwrap()],
        }
    }

    fn snapshot_with_assembly(
        prepared: &InjectedContextItem,
        assembly: InjectedContextEnvelope,
    ) -> InitContextSnapshot {
        InitContextSnapshot {
            prepared_display_item: Some(prepared.clone()),
            assembly: Some(assembly),
            ..Default::default()
        }
    }

    #[test]
    fn can_project_accepts_new_empty_assembly_and_legacy_matching_copy() {
        let canonical = canonical_initialization_item();
        // New write shape: the envelope keeps identity only.
        let empty = snapshot_with_assembly(
            &canonical,
            InjectedContextEnvelope {
                id: canonical.id.clone(),
                injection_reason: canonical.injection_reason.clone(),
                sections: Vec::new(),
            },
        );
        assert!(can_project(&empty, &canonical), "empty assembly derives from prepared");

        // Legacy write shape: an exact copy still matches.
        let legacy = snapshot_with_assembly(
            &canonical,
            InjectedContextEnvelope {
                id: canonical.id.clone(),
                injection_reason: canonical.injection_reason.clone(),
                sections: canonical.sections.clone(),
            },
        );
        assert!(can_project(&legacy, &canonical), "legacy exact copy still matches");
    }

    #[test]
    fn can_project_rejects_legacy_assembly_copy_that_disagrees() {
        let canonical = canonical_initialization_item();
        let mut diverging_sections = canonical.sections.clone();
        diverging_sections[0].text = "different".into();
        let snapshot = snapshot_with_assembly(
            &canonical,
            InjectedContextEnvelope {
                id: canonical.id.clone(),
                injection_reason: canonical.injection_reason.clone(),
                sections: diverging_sections,
            },
        );
        assert!(
            !can_project(&snapshot, &canonical),
            "a non-empty legacy copy must still match exactly"
        );
    }

    #[test]
    fn can_project_rejects_empty_assembly_with_mismatched_identity() {
        let canonical = canonical_initialization_item();
        for (id, reason) in [
            ("other-id".to_string(), canonical.injection_reason.clone()),
            (canonical.id.clone(), Some("compaction".to_string())),
        ] {
            let snapshot = snapshot_with_assembly(
                &canonical,
                InjectedContextEnvelope {
                    id,
                    injection_reason: reason,
                    sections: Vec::new(),
                },
            );
            assert!(
                !can_project(&snapshot, &canonical),
                "empty sections must not make identity checks permissive"
            );
        }
    }

    /// Build a display through the production `extend` (which now applies the
    /// `items_need_display_projection` guard).
    fn build_with_guard(items: Vec<RolloutItem>) -> DisplayRolloutItems {
        DisplayRolloutItems::from(items)
    }

    /// Build a display through the pre-guard cold-batch path: unconditional
    /// `batch_facts` projection before the first append.
    fn build_without_guard(mut items: Vec<RolloutItem>) -> DisplayRolloutItems {
        let mut display = DisplayRolloutItems::default();
        display.record_durable_full_prepared_ids(&items);
        if !items.is_empty() {
            project_cold_batch_unconditional(&mut items);
        }
        display.append_owned_items(items);
        display
    }

    /// A slimmed `TurnContext` shaped exactly like `clone_resumed_display_items`
    /// output: identity kept, every section payload emptied.
    fn slimmed_context(turn_id: &str) -> RolloutItem {
        let canonical = canonical_initialization_item();
        let mut context = TurnContextItem {
            turn_id: Some(turn_id.into()),
            trace_id: None,
            cwd: Default::default(),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "m".into(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(snapshot_with_assembly(
                &canonical,
                InjectedContextEnvelope {
                    id: canonical.id.clone(),
                    injection_reason: canonical.injection_reason.clone(),
                    sections: Vec::new(),
                },
            )),
            final_output_json_schema: None,
            truncation_policy: None,
        };
        let snapshot = context.init_context_snapshot.as_mut().unwrap();
        clear_snapshot_payload(snapshot);
        RolloutItem::TurnContext(context)
    }

    #[tokio::test]
    async fn cold_batch_projection_guard_is_output_identical_when_projectable() {
        // Mixed batch: several already-slimmed contexts plus one genuinely
        // projectable pair. The guard must be true here and both paths must
        // produce identical bytes.
        let mut items = vec![slimmed_context("slim-1"), slimmed_context("slim-2")];
        let (context, event) = projection_fixture().await;
        items.push(context);
        items.push(event);
        items.push(slimmed_context("slim-3"));

        assert!(
            items_need_display_projection(&items),
            "a projectable context must keep the guard true"
        );
        let guarded = build_with_guard(items.clone()).to_vec();
        let unconditional = build_without_guard(items).to_vec();
        assert_eq!(
            serde_json::to_value(&guarded).unwrap(),
            serde_json::to_value(&unconditional).unwrap(),
        );
    }

    #[test]
    fn cold_batch_projection_skip_is_output_identical_when_all_slimmed() {
        // Realistic resume batch: every context already slimmed, so nothing can
        // project. Skipping must match the unconditional path, and the
        // unconditional projection itself must be a no-op here.
        let items = vec![
            slimmed_context("slim-1"),
            slimmed_context("slim-2"),
            slimmed_context("slim-3"),
        ];
        assert!(
            !items_need_display_projection(&items),
            "a fully slimmed batch must let the guard skip the scan"
        );
        let mut unconditional_input = items.clone();
        project_cold_batch_unconditional(&mut unconditional_input);
        assert_eq!(
            serde_json::to_value(&unconditional_input).unwrap(),
            serde_json::to_value(&items).unwrap(),
            "the unconditional projection is a no-op on slimmed items"
        );
        assert_eq!(
            serde_json::to_value(build_with_guard(items.clone()).to_vec()).unwrap(),
            serde_json::to_value(build_without_guard(items).to_vec()).unwrap(),
        );
    }

    #[tokio::test]
    async fn cold_batch_projection_guard_never_skips_a_projectable_batch() {
        // Reverse: if the guard were forced false (never project) the projectable
        // context would keep its payload and diverge. Prove the guard is true and
        // that projection actually changes the bytes, so a false guard is wrong.
        let (context, event) = projection_fixture().await;
        let items = vec![context, event];
        assert!(
            items_need_display_projection(&items),
            "projectable batch must not be skipped"
        );
        let mut projected = items.clone();
        project_cold_batch_unconditional(&mut projected);
        assert_ne!(
            serde_json::to_value(&projected).unwrap(),
            serde_json::to_value(&items).unwrap(),
            "projection must change a projectable context; skipping it would be a bug"
        );
    }

    /// End-to-end shape check: the new write path stores no envelope section
    /// copy, and the round-tripped snapshot still projects.
    #[tokio::test]
    async fn new_snapshot_serializes_without_assembly_sections_and_still_projects() {
        let (_, turn) = crate::session::tests::make_session_and_context().await;
        let canonical = canonical_initialization_item();
        let mut context = turn.to_turn_context_item();
        context.turn_id = Some("dedup-turn".into());
        context.init_context_snapshot = Some(snapshot_with_assembly(
            &canonical,
            InjectedContextEnvelope {
                id: canonical.id.clone(),
                injection_reason: canonical.injection_reason.clone(),
                // This is what every write path now produces.
                sections: Vec::new(),
            },
        ));
        let item = RolloutItem::TurnContext(context);

        let wire = serde_json::to_value(&item).expect("serialize turn context");
        assert_eq!(wire["type"], serde_json::json!("turn_context"));
        let assembly = &wire["payload"]["init_context_snapshot"]["assembly"];
        assert_eq!(
            assembly["sections"],
            serde_json::json!([]),
            "the persisted envelope must not carry a section copy"
        );
        assert_eq!(assembly["id"], serde_json::json!(canonical.id));

        let restored: RolloutItem = serde_json::from_value(wire).expect("deserialize turn context");
        let RolloutItem::TurnContext(restored) = &restored else {
            panic!("expected turn context");
        };
        let snapshot = restored.init_context_snapshot.as_ref().unwrap();
        assert!(
            can_project(snapshot, &canonical),
            "a round-tripped empty-assembly snapshot must still project"
        );
    }

    #[tokio::test]
    async fn legacy_archive_with_assembly_section_copy_still_projects() {
        let (context, canonical) = projection_fixture().await;
        let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &canonical else {
            panic!("expected item completed fact");
        };
        let TurnItem::InjectedContext(canonical_item) = &event.item else {
            panic!("expected injected context fact");
        };
        let RolloutItem::TurnContext(legacy) = &context else {
            panic!("expected turn context");
        };
        let legacy_snapshot = legacy.init_context_snapshot.as_ref().unwrap();
        assert!(
            !legacy_snapshot.assembly.as_ref().unwrap().sections.is_empty(),
            "the fixture must model a legacy archive that still carries a copy"
        );
        assert!(
            can_project(legacy_snapshot, canonical_item),
            "legacy non-empty assembly must remain projectable"
        );

        // Projecting the legacy archive clears both payload copies once the
        // canonical event in the same batch proves the assembly identity.
        let display = DisplayRolloutItems::from(vec![context, canonical]);
        assert_projected(display.stored_at(0).unwrap());
    }

    #[tokio::test]
    async fn projection_cold_owned_and_borrowed_preserve_source_and_metadata() {
        let (context, event) = projection_fixture().await;
        let input = vec![context, event];
        let source = serde_json::to_value(&input).unwrap();
        let cold = DisplayRolloutItems::from(input.clone());
        let mut borrowed = DisplayRolloutItems::default();
        borrowed.extend_from_slice(&input);
        assert_projected(cold.stored_at(0).unwrap());
        assert_items(&cold.to_vec(), &borrowed.to_vec());
        assert_eq!(serde_json::to_value(&input).unwrap(), source);
        assert_items(&[cold.stored_at(1).unwrap().clone()], &[input[1].clone()]);
        let mut expected = input[0].clone();
        if let RolloutItem::TurnContext(context) = &mut expected {
            clear_snapshot_payload(context.init_context_snapshot.as_mut().unwrap());
        }
        assert_items(&[cold.stored_at(0).unwrap().clone()], &[expected]);
    }

    #[tokio::test]
    async fn projection_canonical_install_bounds_ordinary_retention_without_touching_history() {
        let (context, canonical) = projection_fixture().await;
        let mut display = DisplayRolloutItems::from(vec![canonical.clone()]);
        for index in 0..12 {
            let mut ordinary = context.clone();
            let RolloutItem::TurnContext(turn) = &mut ordinary else { unreachable!() };
            turn.turn_id = Some(format!("turn-{index}"));
            let id = turn.turn_id.clone().unwrap();
            display.extend_from_slice(&[ordinary.clone()]);
            display.retain_for_canonical_install(&canonical, Some(&id));
            display.extend(vec![canonical.clone()]);
            let retained = display.stored_items().filter(|item| matches!(item, RolloutItem::TurnContext(_)));
            for item in retained {
                assert_projected(item);
            }
            let RolloutItem::TurnContext(source) = ordinary else { unreachable!() };
            assert!(!source.init_context_snapshot.unwrap().prepared_display_item.unwrap().sections.is_empty());
        }
        assert_eq!(display.stored_items().filter(|item| injected_context(item).is_some()).count(), 1);
    }

    #[tokio::test]
    async fn projection_preserves_legacy_missing_conflicting_and_invalid_snapshots() {
        let (context, canonical) = projection_fixture().await;
        for variant in 0..5 {
            let mut context = context.clone();
            let RolloutItem::TurnContext(turn) = &mut context else { unreachable!() };
            let snapshot = turn.init_context_snapshot.as_mut().unwrap();
            match variant {
                0 => snapshot.prepared_display_item = None,
                1 => snapshot.assembly.as_mut().unwrap().id = "mismatch".into(),
                2 => snapshot.prepared_display_item.as_mut().unwrap().preview = "conflict".into(),
                3 => snapshot.prepared_display_item.as_mut().unwrap().id.clear(),
                _ => {}
            }
            let mut input = vec![context.clone()];
            if variant != 4 { input.push(canonical.clone()); }
            let display = DisplayRolloutItems::from(input);
            assert_items(&[display.stored_at(0).unwrap().clone()], &[context]);
        }
        let mut conflict = canonical.clone();
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut conflict
            && let TurnItem::InjectedContext(context) = &mut event.item
        {
            context.preview = "different".into();
        }
        let display = DisplayRolloutItems::from(vec![context.clone(), canonical, conflict]);
        assert_items(&[display.stored_at(0).unwrap().clone()], &[context]);
    }

    #[tokio::test]
    async fn projection_checkpoint_insert_late_events_and_retractions_keep_evidence_boundaries() {
        let (context, canonical) = projection_fixture().await;
        let mut items = checkpoint(Some(vec![response("summary")]));
        items.extend([context.clone(), canonical.clone()]);
        let mut checkpoint_display = DisplayRolloutItems::default();
        checkpoint_display.append_checkpoint(&items);
        assert_projected(checkpoint_display.stored_at(2).unwrap());
        let mut late = DisplayRolloutItems::from(vec![context.clone()]);
        late.extend(vec![canonical.clone()]);
        assert_items(&[late.stored_at(0).unwrap().clone()], &[context.clone()]);
        // An insertion without a confirmed witness never rewrites its source.
        late.insert(0, context.clone());
        assert_items(&[late.stored_at(0).unwrap().clone()], &[context.clone()]);
        let retracted = RolloutItem::EventMsg(EventMsg::ItemRetracted(
            protocol::protocol::ItemRetractedEvent {
                thread_id: protocol::ThreadId::new(), turn_id: "initial-turn".into(),
                item_ids: vec!["canonical".into()],
            },
        ));
        let guarded = DisplayRolloutItems::from(vec![context.clone(), canonical, retracted]);
        assert_items(&[guarded.stored_at(0).unwrap().clone()], &[context]);
    }

    #[tokio::test]
    async fn projection_nonempty_compact_waits_for_its_own_confirmed_boundary() {
        // The checkpoint suffix intentionally keeps the full snapshot sections
        // until the canonical install confirms the boundary: `can_project`
        // requires non-empty `prepared.sections`, so pre-slimming the suffix
        // would disable the boundary projection. Runtime appends still slim via
        // `append_owned_items`; this compaction intermediate state is transient
        // and cleared by `retain_for_canonical_install`.
        let (mut context, mut canonical) = projection_fixture().await;
        let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut canonical else { unreachable!() };
        let TurnItem::InjectedContext(boundary) = &mut event.item else { unreachable!() };
        boundary.kind = Some(InjectedContextKind::CompactionBoundary);
        boundary.injection_reason = Some("compaction".into());
        boundary.sections[0].placement = Some("compactionBoundary".into());
        let RolloutItem::TurnContext(turn) = &mut context else { unreachable!() };
        turn.turn_id = Some("compact-turn".into());
        let snapshot = turn.init_context_snapshot.as_mut().unwrap();
        snapshot.prepared_display_item = Some(boundary.clone());
        snapshot.assembly = Some(InjectedContextEnvelope {
            id: boundary.id.clone(), injection_reason: boundary.injection_reason.clone(),
            sections: boundary.sections.clone(),
        });
        let mut display = DisplayRolloutItems::from(vec![RolloutItem::ResponseItem(response("old"))]);
        let mut items = checkpoint(Some(vec![response("compacted")]));
        items.extend([context.clone(), canonical.clone()]);
        display.append_checkpoint(&items);
        assert_items(&[display.stored_at(3).unwrap().clone()], &[context]);
        let mut expected = display.to_vec();
        if let RolloutItem::TurnContext(context) = &mut expected[3] {
            clear_snapshot_payload(context.init_context_snapshot.as_mut().unwrap());
        }
        display.retain_for_canonical_install(&canonical, Some("compact-turn"));
        display.extend(vec![canonical]);
        assert_projected(display.stored_at(3).unwrap());
        assert_items(&display.to_vec(), &expected);
    }

    #[tokio::test]
    async fn projection_keeps_invalid_batch_metadata_and_only_checks_one_current_turn() {
        let (context, canonical) = projection_fixture().await;
        for invalid in 0..3 {
            let mut event = canonical.clone();
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut event
                && let TurnItem::InjectedContext(context) = &mut event.item
            {
                match invalid {
                    0 => context.sections[0].order = Some(9),
                    1 => context.sections[0].id = Some("bad".into()),
                    _ => context.sections[0].structured = None,
                }
            }
            let mut same_invalid = context.clone();
            let RolloutItem::TurnContext(turn) = &mut same_invalid else { unreachable!() };
            let snapshot = turn.init_context_snapshot.as_mut().unwrap();
            let invalid_context = injected_context(&event).unwrap();
            snapshot.prepared_display_item = Some(invalid_context.clone());
            snapshot.assembly.as_mut().unwrap().sections = invalid_context.sections.clone();
            let display = DisplayRolloutItems::from(vec![same_invalid.clone(), event]);
            assert_items(&[display.stored_at(0).unwrap().clone()], &[same_invalid]);
        }
        let mut non_injected = canonical.clone();
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut non_injected {
            event.item = TurnItem::Plan(protocol::items::PlanItem {
                id: "canonical".into(), text: "collision".into(),
            });
        }
        let display = DisplayRolloutItems::from(vec![context.clone(), canonical.clone(), non_injected]);
        assert_items(&[display.stored_at(0).unwrap().clone()], &[context.clone()]);

        let mut mismatch = context.clone();
        let RolloutItem::TurnContext(turn) = &mut mismatch else { unreachable!() };
        let id = turn.turn_id.clone().unwrap();
        turn.init_context_snapshot.as_mut().unwrap().assembly.as_mut().unwrap().id = "bad".into();
        let mut display = DisplayRolloutItems::from(vec![mismatch.clone(), context.clone()]);
        display.retain_for_canonical_install(&canonical, Some(&id));
        assert_items(&display.to_vec(), &[mismatch, context]);
    }

    fn assert_items(actual: &[RolloutItem], expected: &[RolloutItem]) {
        assert_eq!(
            serde_json::to_value(actual).unwrap(),
            serde_json::to_value(expected).unwrap()
        );
    }

    fn response(text: &str) -> ResponseItem {
        ResponseItem::Message {
            id: Some("same-id".into()),
            role: "assistant".into(),
            content: vec![protocol::models::ContentItem::OutputText { text: text.into() }],
            phase: None,
        }
    }

    fn checkpoint(replacement: Option<Vec<ResponseItem>>) -> Vec<RolloutItem> {
        let mut items = vec![RolloutItem::Compacted(CompactedItem {
            message: "summary".into(),
            replacement_history: replacement.clone(),
            visible_replacement_history_len: Some(0),
        })];
        items.extend(
            replacement
                .into_iter()
                .flatten()
                .map(RolloutItem::ResponseItem),
        );
        items
    }

    #[test]
    fn checkpoints_preserve_full_order_and_fields_without_retaining_post_copies() {
        let prefix = RolloutItem::ResponseItem(response("old prefix"));
        let mut display = DisplayRolloutItems::from(vec![prefix.clone()]);
        let mut expected = vec![prefix];
        for replacement in [
            None,
            Some(vec![]),
            Some(vec![response("one"), response("two")]),
        ] {
            let items = checkpoint(replacement);
            display.append_checkpoint(&items);
            expected.extend(items);
        }
        assert_eq!(display.materializations(), (0, 0));
        assert_eq!(display.len(), expected.len());
        assert_eq!(display.retained_items().count() + 2, expected.len());
        assert_items(&display.to_vec(), &expected);
        assert_eq!(display.materializations(), (1, 0));
    }

    #[test]
    fn mismatched_or_interleaved_checkpoint_falls_back_losslessly() {
        for mut items in [
            checkpoint(Some(vec![response("nested")])),
            checkpoint(Some(vec![response("nested"), response("second")])),
        ] {
            items[1] = RolloutItem::ResponseItem(response("different"));
            let mut display = DisplayRolloutItems::default();
            display.append_checkpoint(&items);
            assert_eq!(display.retained_items().count(), items.len());
            assert_items(&display.to_vec(), &items);
        }
        let mut items = checkpoint(Some(vec![response("nested")]));
        items.push(RolloutItem::ResponseItem(response("unexpected suffix")));
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&items);
        assert_eq!(display.retained_items().count(), items.len());
        assert_items(&display.to_vec(), &items);
    }

    #[test]
    fn insertion_expands_only_target_group_and_keeps_nested_responses_independent() {
        let first = checkpoint(Some(vec![response("first")]));
        let second = checkpoint(Some(vec![response("second")]));
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&first);
        display.append_checkpoint(&second);
        let inserted = RolloutItem::ResponseItem(response("inserted"));
        display.insert(1, inserted.clone());
        assert_eq!(display.materializations(), (0, 1));
        assert!(matches!(&display.groups[1], Group::Checkpoint { .. }));
        let Group::Items(items) = &mut display.groups[0] else {
            panic!("expanded group")
        };
        items[2] = Arc::new(RolloutItem::ResponseItem(response("changed independent post")));
        let RolloutItem::Compacted(compacted) = items[0].as_ref() else {
            panic!("compacted")
        };
        assert_eq!(compacted.replacement_history, Some(vec![response("first")]));
        let mut expected = first;
        expected.insert(1, inserted);
        expected[2] = RolloutItem::ResponseItem(response("changed independent post"));
        expected.extend(second);
        assert_items(&display.to_vec(), &expected);
    }

    #[test]
    fn snapshot_shares_payloads_without_materializing() {
        let items = vec![
            RolloutItem::ResponseItem(response("one")),
            RolloutItem::ResponseItem(response("two")),
            rollback_item(1),
        ];
        let display = DisplayRolloutItems::from(items.clone());
        assert_eq!(display.materializations(), (0, 0));

        let snapshot = display.snapshot();
        assert_eq!(snapshot.len(), items.len());
        // Pointer table only: every entry must alias the stored payload.
        for (shared, stored) in snapshot.iter().zip(display.retained_items()) {
            assert!(std::ptr::eq(shared.as_ref(), stored));
        }
        // A snapshot is a pointer-table build, not a payload clone, so it must
        // not register as a full materialization.
        assert_eq!(display.materializations(), (0, 0));
    }

    #[test]
    fn snapshot_materializes_only_checkpoint_replacement_history() {
        // `append_checkpoint` only forms a checkpoint group when the tail holds
        // turn-context or event records.
        let suffix = vec![rollback_item(1)];
        let mut items = checkpoint(Some(vec![response("post-one"), response("post-two")]));
        items.extend(suffix);
        let mut display = DisplayRolloutItems::default();
        display.append_checkpoint(&items);
        let Group::Checkpoint { compacted, suffix: stored } = &display.groups[0] else {
            panic!("checkpoint group")
        };

        let snapshot = display.snapshot();
        // compacted + two virtual replacement entries + one suffix item.
        assert_eq!(snapshot.len(), 4);
        assert!(std::ptr::eq(snapshot[0].as_ref(), compacted.as_ref()));
        assert!(std::ptr::eq(snapshot[3].as_ref(), stored[0].as_ref()));
        // The two virtual entries are owned copies of nested replacement items,
        // not pointers into the shared `CompactedItem`.
        assert!(matches!(
            snapshot[1].as_ref(),
            RolloutItem::ResponseItem(item) if *item == response("post-one")
        ));
        assert!(matches!(
            snapshot[2].as_ref(),
            RolloutItem::ResponseItem(item) if *item == response("post-two")
        ));
    }

    #[tokio::test]
    async fn live_snapshot_is_isolated_from_later_canonical_install_and_insert() {
        let (context, canonical) = projection_fixture().await;
        let RolloutItem::TurnContext(turn) = &context else { unreachable!() };
        let turn_id = turn.turn_id.clone().unwrap();
        let mut display = DisplayRolloutItems::from(vec![context.clone()]);

        // A reader keeps this snapshot across both later mutations.
        let snapshot = display.snapshot();
        let before = display.to_vec();

        // `retain_for_canonical_install` rewrites the matching turn in place;
        // copy-on-write must keep the outstanding snapshot untouched.
        display.retain_for_canonical_install(&canonical, Some(&turn_id));
        assert_items(
            &snapshot.iter().map(|item| item.as_ref().clone()).collect::<Vec<_>>(),
            &before,
        );
        assert_ne!(
            serde_json::to_value(display.to_vec()).unwrap(),
            serde_json::to_value(&before).unwrap(),
        );

        // Inserting into a checkpoint group's virtual post-response expands the
        // whole group into owned items; a snapshot taken beforehand must still
        // reflect the pre-insert contents.
        let mut items = checkpoint(Some(vec![response("nested")]));
        items.push(rollback_item(1));
        display.append_checkpoint(&items);
        let stable = display.snapshot();
        let expected = display.to_vec();
        display.insert(2, RolloutItem::ResponseItem(response("inserted")));
        assert_items(
            &stable.iter().map(|item| item.as_ref().clone()).collect::<Vec<_>>(),
            &expected,
        );
        assert_ne!(
            serde_json::to_value(display.to_vec()).unwrap(),
            serde_json::to_value(&expected).unwrap(),
        );
    }

    /// A resumed thread builds a fresh `DisplayRolloutItems`. Its revision must
    /// not repeat a value an earlier instance already published, or a
    /// projection cache keyed on the revision would serve the retired
    /// Session's turns.
    ///
    /// This is the regression test for the per-Session counter collision: with
    /// a per-instance counter both displays would report revision 1 here and
    /// the assertion below would fail.
    #[test]
    fn revision_is_unique_across_rebuilt_displays() {
        let first = DisplayRolloutItems::from(vec![rollback_item(1)]);
        // Simulate unload + resume: a brand-new display with a different item.
        let rebuilt = DisplayRolloutItems::from(vec![rollback_item(2)]);

        assert_ne!(
            first.revision(),
            rebuilt.revision(),
            "a rebuilt display must not reuse an earlier instance's revision"
        );
    }

    /// Appending within one display keeps advancing monotonically, so an
    /// unchanged display still returns a stable revision that a cache can hit.
    #[test]
    fn revision_advances_within_one_display() {
        let mut display = DisplayRolloutItems::default();
        let before = display.revision();
        display.extend(vec![rollback_item(1)]);
        let after = display.revision();

        assert!(after > before, "append must advance the revision");
        assert_eq!(display.revision(), after, "unchanged display is stable");
    }

    #[test]
    fn usage_only_append_keeps_revision_and_display_content() {
        let mut display = DisplayRolloutItems::from(vec![rollback_item(1)]);
        let before_revision = display.revision();
        let before_items = display.to_vec();
        let before_turns = thread_history::build_turns_from_rollout_items(&before_items);
        let usage = usage_batch();

        display.extend(usage.clone());

        assert_eq!(
            display.revision(),
            before_revision,
            "usage-only append must not invalidate the turn projection cache"
        );
        let after_items = display.to_vec();
        assert_eq!(after_items.len(), before_items.len() + usage.len());
        assert_items(&after_items[..before_items.len()], &before_items);
        assert_items(&after_items[before_items.len()..], &usage);
        let after_turns = thread_history::build_turns_from_rollout_items(&after_items);
        assert_eq!(
            serde_json::to_value(&after_turns).unwrap(),
            serde_json::to_value(&before_turns).unwrap(),
            "usage notifications must not change projected turns"
        );
    }

    #[test]
    fn usage_only_append_through_borrowed_and_resumed_paths_keeps_revision() {
        let usage = usage_batch();

        let mut cold = DisplayRolloutItems::default();
        let cold_before = cold.revision();
        cold.extend_from_slice(&usage);
        assert_eq!(
            cold.revision(),
            cold_before,
            "cold borrowed usage-only append must keep the revision"
        );
        assert_items(&cold.to_vec(), &usage);

        let mut resumed = DisplayRolloutItems::from_resumed(vec![rollback_item(1)]);
        let resumed_before = resumed.revision();
        resumed.extend_from_slice(&usage);
        assert_eq!(
            resumed.revision(),
            resumed_before,
            "resumed borrowed usage-only append must keep the revision"
        );
        assert_items(&resumed.to_vec()[1..], &usage);
    }

    #[test]
    fn mixed_usage_and_visible_append_advances_revision() {
        let mut display = DisplayRolloutItems::from(vec![rollback_item(1)]);
        let before_revision = display.revision();

        display.extend(vec![context_usage_item(2_048), rollback_item(2)]);

        assert!(
            display.revision() > before_revision,
            "a batch with any projected item must still invalidate the cache"
        );
        assert_eq!(display.to_vec().len(), 3);
    }

    #[test]
    fn append_checkpoint_usage_fallback_and_visible_checkpoint_advance_revision() {
        let mut display = DisplayRolloutItems::from(vec![rollback_item(1)]);

        let before_usage_revision = display.revision();
        display.append_checkpoint(&usage_batch());
        assert_eq!(
            display.revision(),
            before_usage_revision,
            "a usage-only checkpoint fallback must keep the revision"
        );
        assert_eq!(display.to_vec().len(), 3);

        let before_checkpoint_revision = display.revision();
        let checkpoint = checkpoint(Some(vec![response("post")]));
        display.append_checkpoint(&checkpoint);
        assert!(
            display.revision() > before_checkpoint_revision,
            "a visible checkpoint must invalidate the cache"
        );
        assert_eq!(display.to_vec().len(), 5);
    }

    /// Measurement-only: attribute Session::new's history-scaling work on a
    /// real rollout head segment. This has no assertions and carries no
    /// regression responsibility; it only prints timings. Ignored by default.
    /// Run with:
    ///   RESTORE_REAL_ROLLOUT=<head segment jsonl> \
    ///     RUST_MIN_STACK=16777216 cargo test --release -p thread-service --lib -- \
    ///     session_new_history_steps_cost --ignored --nocapture
    #[test]
    #[ignore = "requires RESTORE_REAL_ROLLOUT to point at a rollout head segment"]
    #[expect(clippy::print_stderr, reason = "test emits diagnostic output to stderr")]
    fn session_new_history_steps_cost() {
        let Ok(path) = std::env::var("RESTORE_REAL_ROLLOUT") else {
            eprintln!("RESTORE_REAL_ROLLOUT not set; skipping");
            return;
        };
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .expect("runtime");
        runtime.block_on(async move {
            const ITERATIONS: u32 = 3;
            let per = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / ITERATIONS as f64;

            let mut load_total = std::time::Duration::ZERO;
            let mut items = Vec::new();
            for _ in 0..ITERATIONS {
                let started = std::time::Instant::now();
                let snapshot = rollout::RolloutRecorder::load_rollout_snapshot(
                    std::path::Path::new(&path),
                )
                .await
                .expect("load snapshot");
                load_total += started.elapsed();
                items = snapshot.items;
            }
            let in_memory_bytes: usize = items
                .iter()
                .filter_map(|item| serde_json::to_vec(item).ok())
                .map(|b| b.len())
                .sum();
            let item_count = items.len();

            let mut durable_total = std::time::Duration::ZERO;
            for _ in 0..ITERATIONS {
                let started = std::time::Instant::now();
                let _ = durable_full_prepared_ids(&items);
                durable_total += started.elapsed();
            }

            let mut clone_total = std::time::Duration::ZERO;
            for _ in 0..ITERATIONS {
                let started = std::time::Instant::now();
                let _ = clone_resumed_display_items(&items);
                clone_total += started.elapsed();
            }

            // Production feeds the cache and presentation steps the slim
            // `display_rollout_items` (see `bootstrap.rs`), not the full
            // resumed history, so measure against the same slimmed input.
            let display_items = clone_resumed_display_items(&items);

            let mut cache_total = std::time::Duration::ZERO;
            for _ in 0..ITERATIONS {
                let started = std::time::Instant::now();
                let _ = crate::cache_usage::CacheUsageState::from_rollout(
                    "measurement-epoch".to_string(),
                    &display_items,
                );
                cache_total += started.elapsed();
            }

            // Approximate, non-production cost: the real path runs this in
            // `apply_rollout_reconstruction` against the live `TurnContext`
            // (with its resolved truncation policy), not the persisted
            // `TurnContextItem`. Treat as an order-of-magnitude reference only.
            let turn_context = items
                .iter()
                .find_map(|item| match item {
                    RolloutItem::TurnContext(ctx) => Some(ctx.clone()),
                    _ => None,
                })
                .expect("a TurnContext");
            let mut reconstruct_total = std::time::Duration::ZERO;
            for _ in 0..ITERATIONS {
                let started = std::time::Instant::now();
                let _ = rollout_api::reconstruct_history_from_rollout(
                    &items,
                    rollout_api::RolloutReconstructionOptions {
                        truncation_policy: turn_context
                            .truncation_policy
                            .unwrap_or(protocol::protocol::TruncationPolicy::Tokens(usize::MAX)),
                        summary_prefix: Some(crate::compact::SUMMARY_PREFIX),
                    },
                );
                reconstruct_total += started.elapsed();
            }

            // Fresh snapshot per iteration so each round does the same work;
            // reusing one would no-op after the first fill.
            let mut hydrate_total = std::time::Duration::ZERO;
            for _ in 0..ITERATIONS {
                let mut presentation =
                    thread_service_api::LiveThreadPresentationSnapshot::default();
                let started = std::time::Instant::now();
                crate::live_thread_presentation::hydrate_presentation_from_rollout_items(
                    &mut presentation,
                    &display_items,
                );
                hydrate_total += started.elapsed();
            }

            eprintln!(
                "session new history steps: {item_count} items, {:.1} MB in-memory (deduped)",
                in_memory_bytes as f64 / 1e6
            );
            eprintln!("  load_rollout_snapshot            : {:.3} ms/iter", per(load_total));
            eprintln!("  durable_full_prepared_ids        : {:.3} ms/iter", per(durable_total));
            eprintln!("  clone_resumed_display_items      : {:.3} ms/iter", per(clone_total));
            eprintln!("  CacheUsageState::from_rollout    : {:.3} ms/iter", per(cache_total));
            eprintln!(
                "  reconstruct_history_from_rollout : {:.3} ms/iter (approx; real path uses live TurnContext)",
                per(reconstruct_total)
            );
            eprintln!(
                "  hydrate_presentation             : {:.3} ms/iter (only when no stored presentation)",
                per(hydrate_total)
            );
        });
    }
}

enum Group {
    Items(Vec<Arc<RolloutItem>>),
    // Bootstrap's packed resume history is not an append target.
    ResumedPrefix(Vec<Arc<RolloutItem>>),
    Checkpoint {
        compacted: Arc<RolloutItem>,
        suffix: Vec<Arc<RolloutItem>>,
    },
}

#[derive(Clone, Copy)]
pub(crate) enum DisplayItemRef<'a> {
    Stored(&'a Arc<RolloutItem>),
    PostResponse(&'a ResponseItem),
}

impl DisplayItemRef<'_> {
    fn owned(self) -> RolloutItem {
        match self {
            Self::Stored(item) => item.as_ref().clone(),
            Self::PostResponse(item) => RolloutItem::ResponseItem(item.clone()),
        }
    }
}

impl Group {
    fn parts(&self) -> (&[Arc<RolloutItem>], &[ResponseItem], &[Arc<RolloutItem>]) {
        match self {
            Self::Items(items) | Self::ResumedPrefix(items) => (items, &[], &[]),
            Self::Checkpoint { compacted, suffix } => {
                let RolloutItem::Compacted(item) = compacted.as_ref() else {
                    unreachable!()
                };
                (
                    std::slice::from_ref(compacted),
                    item.replacement_history
                        .as_deref()
                        .expect("validated checkpoint"),
                    suffix,
                )
            }
        }
    }

    fn iter(&self) -> impl DoubleEndedIterator<Item = DisplayItemRef<'_>> + Clone {
        let (head, post, suffix) = self.parts();
        head.iter()
            .map(DisplayItemRef::Stored)
            .chain(post.iter().map(DisplayItemRef::PostResponse))
            .chain(suffix.iter().map(DisplayItemRef::Stored))
    }

    fn len(&self) -> usize {
        let (head, post, suffix) = self.parts();
        head.len() + post.len() + suffix.len()
    }
}

impl From<Vec<RolloutItem>> for DisplayRolloutItems {
    fn from(items: Vec<RolloutItem>) -> Self {
        let mut result = Self::default();
        result.record_durable_full_prepared_ids(&items);
        result.extend(items);
        result
    }
}

impl DisplayRolloutItems {
    pub(super) fn from_resumed(items: Vec<RolloutItem>) -> Self {
        let mut display = Self::from(items);
        if let Some(group @ Group::Items(_)) = display.groups.first_mut() {
            let Group::Items(items) = group else { unreachable!() };
            *group = Group::ResumedPrefix(std::mem::take(items));
        }
        display
    }

    /// Replace this mirror in place with a full replay, keeping the revision
    /// monotonic.
    ///
    /// A rollback can reproduce an item sequence that an earlier revision
    /// already produced (e.g. rollback then re-run the same turn), so the new
    /// state must not reuse an old revision number or a stale projection would
    /// be served.
    pub(super) fn replace_with_full_replay(&mut self, items: Vec<RolloutItem>) {
        let next_revision = next_display_revision();
        let mut replacement = Self::default();
        replacement.record_durable_full_prepared_ids(&items);
        let items = items
            .into_iter()
            .map(|mut item| {
                slim_turn_context_payload(&mut item);
                item
            })
            .collect::<Vec<_>>();
        replacement.extend(items);
        replacement.revision = next_revision;
        *self = replacement;
    }

    pub(super) fn capacity_sample(&mut self) -> Option<super::payload_capacity_probe::Sample> {
        use super::payload_capacity_probe as probe;
        if !probe::claim(&mut self.capacity_sample_attempted, || !self.groups.is_empty(), false) {
            return None;
        }
        Some(self.measure_capacity())
    }

    pub(super) fn measure_capacity(&self) -> super::payload_capacity_probe::Sample {
        use super::payload_capacity_probe as probe;
        let mut sample = probe::Sample::new::<Group>(0, self.groups.capacity(), self.groups.len());
        for slot in 0..sample.roots_selected {
            let group = &self.groups[probe::index(self.groups.len(), sample.roots_selected, slot)];
            sample.root(|walker| match group {
                Group::Items(items) | Group::ResumedPrefix(items) => {
                    walker.vector(items, |walker, item| walker.rollout(item.as_ref()));
                }
                Group::Checkpoint { compacted, suffix } => {
                    walker.rollout(compacted.as_ref());
                    walker.vector(suffix, |walker, item| walker.rollout(item.as_ref()));
                }
            });
        }
        sample
    }

    pub(crate) fn iter(&self) -> impl DoubleEndedIterator<Item = DisplayItemRef<'_>> + Clone {
        self.groups.iter().flat_map(Group::iter)
    }

    /// These consumers intentionally inspect stored events/meta/markers only.
    pub(crate) fn stored_items(&self) -> impl DoubleEndedIterator<Item = &RolloutItem> + Clone {
        self.iter().filter_map(|item| match item {
            DisplayItemRef::Stored(item) => Some(item.as_ref()),
            DisplayItemRef::PostResponse(_) => None,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.groups.iter().map(Group::len).sum()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn to_vec(&self) -> Vec<RolloutItem> {
        #[cfg(test)]
        self.full_materializations
            .set(self.full_materializations.get() + 1);
        self.iter().map(DisplayItemRef::owned).collect()
    }

    /// Copies only the pointer table: no payload traversal, no deep clone.
    ///
    /// A checkpoint group's `replacement_history` entries are virtual display
    /// items nested inside the compacted payload, so they are materialized here
    /// (the protocol type stays untouched). Every other item is shared.
    pub(crate) fn snapshot(&self) -> Vec<Arc<RolloutItem>> {
        let mut out = Vec::with_capacity(self.len());
        for group in &self.groups {
            match group {
                Group::Items(items) | Group::ResumedPrefix(items) => {
                    out.extend(items.iter().cloned());
                }
                Group::Checkpoint { compacted, suffix } => {
                    out.push(Arc::clone(compacted));
                    if let RolloutItem::Compacted(item) = compacted.as_ref()
                        && let Some(replacement) = item.replacement_history.as_deref()
                    {
                        out.extend(
                            replacement
                                .iter()
                                .cloned()
                                .map(|item| Arc::new(RolloutItem::ResponseItem(item))),
                        );
                    }
                    out.extend(suffix.iter().cloned());
                }
            }
        }
        out
    }

    pub(crate) fn extend(&mut self, mut items: Vec<RolloutItem>) {
        if items.is_empty() {
            return;
        }
        self.record_durable_full_prepared_ids(&items);
        if self.groups.is_empty() && items_need_display_projection(&items) {
            let facts = batch_facts(&items);
            let project = items.iter().map(|item| batch_canonical(item, &facts).is_some())
                .collect::<Vec<_>>();
            for (item, project) in items.iter_mut().zip(project) {
                if project && let RolloutItem::TurnContext(context) = item {
                    clear_snapshot_payload(context.init_context_snapshot.as_mut().expect("proved snapshot"));
                }
            }
        }
        self.append_owned_items(items);
    }

    fn append_owned_items(&mut self, mut items: Vec<RolloutItem>) {
        if items.is_empty() { return; }
        if items.iter().any(|item| !is_turn_projection_neutral(item)) {
            self.bump_revision();
        }
        self.record_durable_full_prepared_ids(&items);
        if !self.groups.is_empty() {
            // Runtime append onto an already-populated display. `groups` is
            // non-empty for every append after the cold first batch: a resumed
            // display starts with a `ResumedPrefix` group, and a compacted one
            // with a `Checkpoint` group. Drop the per-turn `init_context_snapshot`
            // payload the display never reads so a long session does not grow by
            // ~1MB per turn. The cold first batch (`groups` empty here) keeps its
            // `batch_canonical` projection contract untouched.
            for item in &mut items {
                slim_turn_context_payload(item);
            }
        }
        let items = items.into_iter().map(Arc::new).collect::<Vec<_>>();
        if let Some(Group::Items(tail)) = self.groups.last_mut() {
            tail.extend(items);
        } else {
            self.groups.push(Group::Items(items));
        }
    }

    pub(crate) fn extend_from_slice(&mut self, items: &[RolloutItem]) {
        if !self.groups.is_empty() {
            self.extend(items.iter().map(clone_for_display).collect());
            return;
        }
        let facts = batch_facts(items);
        let items = items.iter().map(|item| match item {
            RolloutItem::EventMsg(EventMsg::SessionConfigured(_)) => clone_for_display(item),
            _ => clone_batch_item(item, &facts),
        }).collect();
        self.append_owned_items(items);
    }

    pub(crate) fn append_checkpoint(&mut self, items: &[RolloutItem]) {
        // A checkpoint batch durably writes its full reference `TurnContext`
        // into the new segment, so its prepared id owns the payload from here on.
        self.record_durable_full_prepared_ids(items);
        let Some(RolloutItem::Compacted(compacted)) = items.first() else {
            self.extend_from_slice(items);
            return;
        };
        let Some(replacement) = compacted.replacement_history.as_ref() else {
            self.extend_from_slice(items);
            return;
        };
        let Some(post) = items.get(1..1 + replacement.len()) else {
            self.extend_from_slice(items);
            return;
        };
        let equal = post.iter().zip(replacement).all(|(post, replacement)| {
            matches!(post, RolloutItem::ResponseItem(item) if item == replacement)
        });
        let suffix = &items[1 + replacement.len()..];
        if !equal
            || suffix
                .iter()
                .any(|item| !matches!(item, RolloutItem::TurnContext(_) | RolloutItem::EventMsg(_)))
        {
            self.extend_from_slice(items);
            return;
        }
        let suffix = if self.groups.is_empty() {
            let facts = batch_facts(items);
            suffix.iter().map(|item| clone_batch_item(item, &facts)).collect()
        } else {
            suffix.to_vec()
        };
        self.bump_revision();
        self.groups.push(Group::Checkpoint {
            compacted: Arc::new(items[0].clone()),
            suffix: suffix.into_iter().map(Arc::new).collect(),
        });
    }

    /// Retractions/canonicalization only mutate event records. Virtual responses
    /// are not event aliases and are never silently changed through this method.
    pub(crate) fn retain_events(&mut self, mut keep: impl FnMut(&RolloutItem) -> bool) {
        self.bump_revision();
        for group in &mut self.groups {
            let items = match group {
                Group::Items(items) | Group::ResumedPrefix(items) => items,
                Group::Checkpoint { suffix, .. } => suffix,
            };
            items.retain(|item| {
                !matches!(item.as_ref(), RolloutItem::EventMsg(_)) || keep(item.as_ref())
            });
        }
    }

    /// Called only while installing this already validated, flushed canonical
    /// event under the same display lock. Reuse the existing variant-removal
    /// traversal; never scan history just to recover projection evidence.
    pub(super) fn retain_for_canonical_install(&mut self, canonical: &RolloutItem, turn_id: Option<&str>) {
        let Some(context) = injected_context(canonical) else { return };
        // Payloads are rewritten in place via `Arc::make_mut`, which can keep
        // both the item count and the `Arc` identity unchanged, so this must
        // bump explicitly rather than rely on any structural signal.
        self.bump_revision();
        let mut candidate_seen = false;
        for group in &mut self.groups {
            let items = match group {
                Group::Items(items) | Group::ResumedPrefix(items) => items,
                Group::Checkpoint { suffix, .. } => suffix,
            };
            items.retain_mut(|item| {
                let projects_this_turn = matches!(
                    item.as_ref(),
                    RolloutItem::TurnContext(turn)
                        if turn_id.is_some()
                            && turn.turn_id.as_deref() == turn_id
                            && !candidate_seen
                );
                if projects_this_turn {
                    candidate_seen = true;
                    // Only the single matched item pays for a copy when a
                    // reader still holds a snapshot.
                    project_owned(Arc::make_mut(item), context);
                }
                injected_context(item.as_ref())
                    .is_none_or(|existing| existing.id != context.id)
            });
        }
    }

    pub(crate) fn stored_at(&self, index: usize) -> Option<&RolloutItem> {
        match self.iter().nth(index)? {
            DisplayItemRef::Stored(item) => Some(item),
            DisplayItemRef::PostResponse(_) => None,
        }
    }

    pub(crate) fn insert(&mut self, mut index: usize, item: RolloutItem) {
        self.bump_revision();
        self.record_durable_full_prepared_ids(std::slice::from_ref(&item));
        for group_index in 0..self.groups.len() {
            let len = self.groups[group_index].len();
            if index > len
                || (index == len && matches!(&self.groups[group_index], Group::ResumedPrefix(_)))
            {
                index -= len;
                continue;
            }
            match &mut self.groups[group_index] {
                Group::Items(items) | Group::ResumedPrefix(items) => {
                    items.insert(index, Arc::new(item));
                }
                Group::Checkpoint { compacted, suffix } => {
                    let RolloutItem::Compacted(compact) = compacted.as_ref() else {
                        unreachable!()
                    };
                    let suffix_start = 1 + compact.replacement_history.as_ref().unwrap().len();
                    if index >= suffix_start {
                        suffix.insert(index - suffix_start, Arc::new(item));
                    } else if index == 0 {
                        self.groups
                            .insert(group_index, Group::Items(vec![Arc::new(item)]));
                    } else {
                        // Editing one formerly independent post response must not
                        // mutate its nested replacement. Only this group expands.
                        let mut expanded: Vec<_> = self.groups[group_index]
                            .iter()
                            .map(|item| Arc::new(item.owned()))
                            .collect();
                        expanded.insert(index, Arc::new(item));
                        self.groups[group_index] = Group::Items(expanded);
                        #[cfg(test)]
                        {
                            self.local_materializations += 1;
                        }
                    }
                }
            }
            return;
        }
        self.extend(vec![item]);
    }

    #[cfg(test)]
    pub(crate) fn materializations(&self) -> (usize, usize) {
        (
            self.full_materializations.get(),
            self.local_materializations,
        )
    }

    #[cfg(test)]
    pub(crate) fn retained_items(&self) -> impl Iterator<Item = &RolloutItem> {
        self.groups.iter().flat_map(|group| {
            let (head, _, suffix) = group.parts();
            head.iter().chain(suffix).map(std::convert::AsRef::as_ref)
        })
    }

    #[cfg(test)]
    pub(crate) fn container_capacity_bytes(&self) -> usize {
        self.groups.capacity() * std::mem::size_of::<Group>()
            + self
                .groups
                .iter()
                .map(|group| match group {
                    Group::Items(items) | Group::ResumedPrefix(items) => {
                        items.capacity() * std::mem::size_of::<Arc<RolloutItem>>()
                    }
                    Group::Checkpoint { suffix, .. } => {
                        suffix.capacity() * std::mem::size_of::<Arc<RolloutItem>>()
                    }
                })
                .sum::<usize>()
    }
}
