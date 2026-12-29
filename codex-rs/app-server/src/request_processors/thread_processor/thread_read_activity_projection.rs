use super::*;
use app_server_protocol::CommandExecutionNotificationKind;
use app_server_protocol::CommandExecutionStatus;
use app_server_protocol::is_legacy_structured_assistant_message_text;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::CompactedItem;
use protocol::protocol::EventMsg;
use protocol::subscriptions::PersistedSubscription;
use rollout::EventPersistenceMode;
use rollout::is_persisted_rollout_item;
use std::collections::HashMap;
use std::collections::HashSet;

pub(super) fn restore_persisted_display_turns(thread: &mut Thread, persisted_turns: &[Turn]) {
    remove_ordinary_initialization_display_items(&mut thread.turns);
    restore_persisted_flat_compaction_display_turns(thread, persisted_turns);
    restore_persisted_injected_context_turns(thread, persisted_turns);
    reconcile_command_execution_exit_notifications(thread);
}

/// Bundled three-step restore kept for its own tests; the cold turn/start path
/// times the steps separately, so this has no non-test caller.
#[cfg(test)]
pub(crate) fn restore_persisted_display_turns_from_rollout_items(
    thread: &mut Thread,
    rollout_items: &[RolloutItem],
) {
    apply_thread_cache_usage_from_rollout_items(thread, rollout_items);
    prepare_persisted_display_projection(thread_id_for_display_projection(thread), rollout_items)
        .apply(thread);
}

/// Display replay needs each context's position and turn ID, including an
/// absent ID (the row still clears a pending compact summary echo).
/// These rows are only for the display builder; runtime receives the originals.
pub(crate) fn compact_native_turn_resume_display_input(items: &[RolloutItem]) -> Vec<RolloutItem> {
    items
        .iter()
        .map(|item| match item {
            RolloutItem::TurnContext(context) => {
                use protocol::protocol::AskForApproval;
                use protocol::protocol::SandboxPolicy;
                use protocol::protocol::TurnContextItem;
                RolloutItem::TurnContext(TurnContextItem {
                    turn_id: context.turn_id.clone(),
                    trace_id: None,
                    cwd: Default::default(),
                    current_date: None,
                    timezone: None,
                    approval_policy: AskForApproval::Never,
                    sandbox_policy: SandboxPolicy::DangerFullAccess,
                    permission_profile: None,
                    network: None,
                    file_system_sandbox_policy: None,
                    model: String::new(),
                    personality: None,
                    collaboration_mode: None,
                    effort: None,
                    summary: protocol::config_types::ReasoningSummary::Auto,
                    user_instructions: None,
                    developer_instructions: None,
                    init_context_snapshot: None,
                    final_output_json_schema: None,
                    truncation_policy: None,
                })
            }
            other => other.clone(),
        })
        .collect()
}

pub(crate) struct PersistedDisplayProjection {
    persisted_turns: Vec<Turn>,
    history_compaction_count: u32,
}

pub(crate) fn prepare_persisted_display_projection(
    thread_id: Option<ThreadId>,
    rollout_items: &[RolloutItem],
) -> PersistedDisplayProjection {
    let projection_items = compact_display_projection_rollout_items(rollout_items, thread_id);
    prepare_persisted_display_projection_from_items(projection_items)
}

/// Same as [`prepare_persisted_display_projection`] but consumes the caller's
/// items. Use this when the caller no longer needs them: it avoids cloning
/// every kept item in the display projection.
pub(crate) fn prepare_persisted_display_projection_owned(
    thread_id: Option<ThreadId>,
    rollout_items: Vec<RolloutItem>,
) -> PersistedDisplayProjection {
    let projection_items = compact_display_projection_owned_rollout_items(rollout_items, thread_id);
    prepare_persisted_display_projection_from_items(projection_items)
}

fn prepare_persisted_display_projection_from_items(
    projection_items: Vec<RolloutItem>,
) -> PersistedDisplayProjection {
    let mut persisted_turns = thread_history::build_turns_from_rollout_items(&projection_items);
    merge_associated_compaction_tools(&mut persisted_turns);
    for (turn_id, item) in boundary_facts_from_rollout_items(&projection_items) {
        if !persisted_turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .any(|candidate| candidate.id() == item.id())
        {
            persisted_turns.insert(
                0,
                Turn {
                    id: turn_id,
                    items: vec![item].into(),
                    items_view: TurnItemsView::Full,
                    status: TurnStatus::Completed,
                    error: None,
                    started_at: None,
                    completed_at: None,
                    duration_ms: None,
                },
            );
        }
    }
    PersistedDisplayProjection {
        persisted_turns,
        history_compaction_count: super::support::persisted_compaction_count(&projection_items),
    }
}

impl PersistedDisplayProjection {
    pub(crate) fn apply(self, thread: &mut Thread) {
        thread.stats = Some(super::support::thread_stats_from_compaction_count(
            self.history_compaction_count,
            thread.path.as_deref(),
        ));
        restore_persisted_display_turns(thread, &self.persisted_turns);
        apply_runtime_activity_items_from_turns(thread, &self.persisted_turns);
        prune_turns_to_latest_compaction_boundary(&mut thread.turns);
        place_compaction_initialization_after_summary(&mut thread.turns);
    }
}

/// Everything the cold `thread/read` resume derives from the rollout before it
/// builds the loaded thread: the display projection plus the two cheap scans
/// that read the same items.
pub(crate) struct PreparedColdDisplay {
    /// The rollout items, handed back so the caller's restore still consumes the
    /// identical history (no clone).
    pub(crate) history: Vec<RolloutItem>,
    pub(crate) display: PersistedDisplayProjection,
    pub(crate) cache_usage: protocol::protocol::CacheUsageSnapshot,
    pub(crate) has_history_subscriptions: bool,
}

/// Prepare the cold-resume display projection on the blocking pool.
///
/// The projection is synchronous CPU over the whole rollout (measured ~54ms on
/// a 37.9MB head segment), and the cache-usage replay and subscription scan are
/// two more passes over the same items. Running them on the async worker starves
/// concurrent reads/listeners, so the owned `history` is moved into a blocking
/// task, the derived values are computed there, and the `history` is moved
/// straight back out (handed out and returned without a clone) so the caller's
/// restore still consumes the identical items.
///
/// A projection panic is re-raised via `resume_unwind` so it stays as observable
/// as the inline run; a cancelled task aborts loudly rather than silently
/// dropping the display.
pub(crate) async fn prepare_cold_display_blocking(
    thread_id: ThreadId,
    history: Vec<RolloutItem>,
) -> PreparedColdDisplay {
    let join = tokio::task::spawn_blocking(move || {
        // Use the borrowed projection on the owned items (exactly what the
        // inline path did), so the history can be handed back for the restore.
        // This adds no clone beyond what the inline borrowed projection already
        // did; the owned variant cannot be used here because the caller still
        // needs the items.
        let cache_usage =
            thread_service::cache_usage_from_rollout(&thread_id.to_string(), &history);
        let has_history_subscriptions = history_has_active_subscriptions(&history);
        let display = prepare_persisted_display_projection(Some(thread_id), &history);
        PreparedColdDisplay {
            history,
            display,
            cache_usage,
            has_history_subscriptions,
        }
    });
    match join.await {
        Ok(prepared) => prepared,
        Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
        Err(err) => panic!("cold display projection task was cancelled: {err}"),
    }
}

/// Apply a prepared cold display projection to the loaded thread on the blocking
/// pool.
///
/// `apply` moves the freshly-built turns into `thread.turns` (a deep copy) and
/// then prunes/reorders them — measured ~43ms on the same segment. The owned
/// `thread` and `display` are moved in and the mutated thread is moved back out,
/// so nothing is cloned. Same panic/cancel contract as the prepare helper.
pub(crate) async fn apply_cold_display_blocking(
    mut thread: Thread,
    display: PersistedDisplayProjection,
) -> Thread {
    let join = tokio::task::spawn_blocking(move || {
        display.apply(&mut thread);
        thread
    });
    match join.await {
        Ok(thread) => thread,
        Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
        Err(err) => panic!("cold display apply task was cancelled: {err}"),
    }
}

/// Whether the persisted history's latest `session_meta` carries non-empty
/// active subscriptions. Shared by the cold-resume display offload and the
/// `thread/read` restore path; it only reads `SessionMeta` lines.
pub(crate) fn history_has_active_subscriptions(items: &[RolloutItem]) -> bool {
    items
        .iter()
        .rev()
        .find_map(|item| match item {
            RolloutItem::SessionMeta(meta_line) => meta_line.meta.subscriptions.as_ref(),
            RolloutItem::TurnContext(_)
            | RolloutItem::ResponseItem(_)
            | RolloutItem::Compacted(_)
            | RolloutItem::EventMsg(_) => None,
        })
        .is_some_and(|subscriptions| {
            super::support::has_active_backend_subscriptions(subscriptions)
        })
}

fn boundary_facts_from_rollout_items(rollout_items: &[RolloutItem]) -> Vec<(String, ThreadItem)> {
    let mut compaction_boundary = None;
    let mut legacy_compaction_tools = None;
    for rollout_item in rollout_items {
        let RolloutItem::EventMsg(event) = rollout_item else {
            continue;
        };
        let app_server_protocol::ProjectedEventItem::Completed { turn_id, item, .. } =
            (match app_server_protocol::project_event_msg_item(event) {
                Some(projected) => projected,
                None => continue,
            })
        else {
            continue;
        };
        let is_compaction_boundary = matches!(
            &item,
            ThreadItem::InjectedContext {
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                ..
            }
        );
        let is_compaction_tools = matches!(
            &item,
            ThreadItem::InjectedContext {
                kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                ..
            }
        );
        if is_compaction_boundary {
            compaction_boundary = Some((turn_id, item));
        } else if is_compaction_tools {
            legacy_compaction_tools = Some((turn_id, item));
        }
    }
    compaction_boundary
        .or(legacy_compaction_tools)
        .into_iter()
        .collect()
}

pub(crate) fn build_display_turns_from_rollout_items(rollout_items: &[RolloutItem]) -> Vec<Turn> {
    let projection_items = compact_display_projection_rollout_items(rollout_items, None);
    build_display_turns_from_projection_items(&projection_items)
}

pub(crate) fn build_display_turns_from_rollout_items_for_thread(
    rollout_items: &[RolloutItem],
    thread_id: ThreadId,
) -> Vec<Turn> {
    let projection_items = compact_display_projection_rollout_items(rollout_items, Some(thread_id));
    build_display_turns_from_projection_items(&projection_items)
}

/// Timed variant of [`build_display_turns_from_rollout_items_for_thread`] used
/// by the cold `thread/read` path. `timings` is `None` on every other caller;
/// even when present, clocks are read only if `trace_enabled` is set, so the
/// normal install pays nothing. The steps and their order are identical.
pub(crate) fn build_display_turns_from_rollout_items_for_thread_timed(
    rollout_items: &[RolloutItem],
    thread_id: ThreadId,
    mut timings: Option<&mut ThreadReadTimings>,
) -> Vec<Turn> {
    let trace = timings.as_ref().is_some_and(|t| t.trace_enabled);
    let projection_started = trace.then(std::time::Instant::now);
    let projection_items = compact_display_projection_rollout_items(rollout_items, Some(thread_id));
    if let (Some(started), Some(t)) = (projection_started, timings.as_deref_mut()) {
        t.view_projection = Some(started.elapsed());
    }
    let build_started = trace.then(std::time::Instant::now);
    let mut turns = thread_history::build_turns_from_rollout_items(&projection_items);
    if let (Some(started), Some(t)) = (build_started, timings.as_deref_mut()) {
        t.view_build_turns = Some(started.elapsed());
    }
    let merge_started = trace.then(std::time::Instant::now);
    merge_associated_compaction_tools(&mut turns);
    if let (Some(started), Some(t)) = (merge_started, timings) {
        t.view_merge_tools = Some(started.elapsed());
    }
    turns
}

fn build_display_turns_from_projection_items(projection_items: &[RolloutItem]) -> Vec<Turn> {
    let mut turns = thread_history::build_turns_from_rollout_items(projection_items);
    merge_associated_compaction_tools(&mut turns);
    turns
}

/// One input to the display projection.
///
/// `Borrowed` is the zero-clone fast path: it is only ever read. `CloneOnKeep`
/// backs the slice entry points: the item is cloned only after the
/// filter/normalize stage decides to keep it, so filtered-out items are never
/// cloned. `Owned` moves an item that the caller already owns.
enum DisplaySlot<'a> {
    Borrowed(&'a RolloutItem),
    CloneOnKeep(&'a RolloutItem),
    Owned(RolloutItem),
}

impl DisplaySlot<'_> {
    fn item(&self) -> &RolloutItem {
        match self {
            DisplaySlot::Borrowed(item) | DisplaySlot::CloneOnKeep(item) => item,
            DisplaySlot::Owned(item) => item,
        }
    }
}

struct DisplayProjection<'a> {
    slots: Vec<DisplaySlot<'a>>,
    needs_owned: bool,
}

/// How `normalize_injected_context_for_display` treats a single item.
///
/// This is the single source of truth for stage A: the owned rewrite, the
/// borrowed keep/skip decision, and the fallback probe all read it.
enum DisplayContextDisposition {
    Keep,
    Drop,
    Rewrite(protocol::items::InjectedContextKind),
}

fn classify_injected_context_for_display(item: &RolloutItem) -> DisplayContextDisposition {
    let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item else {
        return DisplayContextDisposition::Keep;
    };
    let protocol::items::TurnItem::InjectedContext(context) = &event.item else {
        return DisplayContextDisposition::Keep;
    };
    match context.kind {
        Some(protocol::items::InjectedContextKind::Initialization)
            if context.injection_reason.as_deref() == Some("compaction") =>
        {
            DisplayContextDisposition::Rewrite(
                protocol::items::InjectedContextKind::CompactionBoundary,
            )
        }
        Some(protocol::items::InjectedContextKind::InitializationTools)
            if context.injection_reason.as_deref() == Some("compaction") =>
        {
            DisplayContextDisposition::Rewrite(
                protocol::items::InjectedContextKind::CompactionTools,
            )
        }
        Some(
            protocol::items::InjectedContextKind::Initialization
            | protocol::items::InjectedContextKind::InitializationTools,
        ) => DisplayContextDisposition::Drop,
        _ => DisplayContextDisposition::Keep,
    }
}

/// Whether the borrowed display projection would still need the full owned
/// fallback. Single injected-context kind rewrites, duplicate
/// compaction-boundary collapse and legacy summary insertion are all handled in
/// place now, so no stage currently sets `needs_owned`; the mechanism (and this
/// probe) is intentionally retained so the probe and the builder keep running
/// the same pipeline and future whole-history rewrites have a same-sourced hook.
///
/// Runs the same [`project_display_slots`] pipeline as the borrowed builder in
/// probe mode, so the probe and the transform cannot drift apart. The production
/// entry point asks the builder directly; this exists for tests that assert the
/// path-selection conclusion.
#[cfg(test)]
pub(crate) fn display_projection_requires_owned_rewrite(
    rollout_items: &[&RolloutItem],
    requested_thread_id: Option<ThreadId>,
) -> bool {
    let slots = rollout_items
        .iter()
        .map(|item| DisplaySlot::Borrowed(item))
        .collect();
    project_display_slots(slots, requested_thread_id, false).needs_owned
}

pub(crate) fn build_display_turns_from_owned_rollout_items(
    rollout_items: Vec<RolloutItem>,
) -> Vec<Turn> {
    let projection_items = compact_display_projection_owned_rollout_items(rollout_items, None);
    build_display_turns_from_projection_items(&projection_items)
}

pub(crate) fn build_display_turns_from_owned_rollout_items_for_thread(
    rollout_items: Vec<RolloutItem>,
    thread_id: ThreadId,
) -> Vec<Turn> {
    let projection_items =
        compact_display_projection_owned_rollout_items(rollout_items, Some(thread_id));
    build_display_turns_from_projection_items(&projection_items)
}

/// Borrowed projection fast path.
///
/// Runs the same pipeline as the probe. A single injected-context kind rewrite
/// and legacy summary insertion are materialized in place (one owned clone each)
/// and handled here; duplicate compaction-boundary collapse is also handled in
/// place. No stage currently sets `needs_owned`, so this returns `Some` today;
/// it still returns `None` defensively if a future whole-history rewrite ever
/// sets `needs_owned`, in which case the caller runs the owned path.
fn build_display_turns_from_borrowed_rollout_items(
    rollout_items: &[&RolloutItem],
    requested_thread_id: Option<ThreadId>,
) -> Option<Vec<Turn>> {
    let slots = rollout_items
        .iter()
        .map(|item| DisplaySlot::Borrowed(item))
        .collect();
    let DisplayProjection { slots, needs_owned } =
        project_display_slots(slots, requested_thread_id, false);
    if needs_owned {
        return None;
    }
    // The slots now borrow the input items except for the rare single-item
    // rewrites, which materialized an owned copy in place. Borrowing from the
    // still-live slot vector lets us reuse untouched items without cloning the
    // whole history.
    let limited: Vec<&RolloutItem> = slots.iter().map(DisplaySlot::item).collect();
    let mut turns = thread_history::build_turns_from_rollout_item_refs(&limited);
    merge_associated_compaction_tools(&mut turns);
    Some(turns)
}

/// Run the single display-projection pipeline.
///
/// Stages run in order and must stay ordered: filter/normalize drops ordinary
/// initialization before the legacy-summary scan sees the prefix, and collapse
/// replaces a boundary's payload with the newest copy while keeping its first
/// position. In borrowed mode (`owned == false`) a single injected-context kind
/// rewrite and the synthesized legacy summary clone just their one item. No
/// stage currently sets `needs_owned`; it remains as the same-sourced hook for
/// any future whole-history rewrite.
fn project_display_slots<'a>(
    mut slots: Vec<DisplaySlot<'a>>,
    requested_thread_id: Option<ThreadId>,
    owned: bool,
) -> DisplayProjection<'a> {
    let mut needs_owned = false;
    slots = stage_filter_normalize(slots, requested_thread_id, owned, &mut needs_owned);
    slots = stage_collapse_boundaries(slots, owned, &mut needs_owned);
    slots = stage_insert_legacy_summary(slots, owned, &mut needs_owned);
    DisplayProjection { slots, needs_owned }
}

fn stage_filter_normalize<'a>(
    slots: Vec<DisplaySlot<'a>>,
    requested_thread_id: Option<ThreadId>,
    owned: bool,
    _needs_owned: &mut bool,
) -> Vec<DisplaySlot<'a>> {
    let mut kept = Vec::with_capacity(slots.len());
    for slot in slots {
        if !rollout_item_matches_requested_thread(slot.item(), requested_thread_id)
            || !is_persisted_rollout_item(slot.item(), EventPersistenceMode::Limited)
        {
            continue;
        }
        match classify_injected_context_for_display(slot.item()) {
            DisplayContextDisposition::Drop => {}
            DisplayContextDisposition::Keep => kept.push(keep_slot(slot, owned)),
            DisplayContextDisposition::Rewrite(kind) => {
                if owned {
                    kept.push(rewrite_slot(slot, kind));
                } else {
                    // Clone only the single item that needs its injected-context
                    // kind rewritten, instead of materializing the whole
                    // history. The remaining slots stay borrowed.
                    kept.push(DisplaySlot::Owned(rewrite_borrowed_slot(slot.item(), kind)));
                }
            }
        }
    }
    kept
}

/// Clone exactly one item and rewrite its injected-context kind. Used by the
/// borrowed projection so a single rewrite no longer forces a full-history
/// deep clone.
fn rewrite_borrowed_slot(
    item: &RolloutItem,
    kind: protocol::items::InjectedContextKind,
) -> RolloutItem {
    let mut item = item.clone();
    rewrite_injected_context_kind(&mut item, kind);
    item
}

/// In-place rewrite of an item's injected-context kind, if it is one.
fn rewrite_injected_context_kind(
    item: &mut RolloutItem,
    kind: protocol::items::InjectedContextKind,
) {
    if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item
        && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
    {
        context.kind = Some(kind);
    }
}

/// Preserve a kept slot without cloning in borrowed mode; materialize an owned
/// item for `CloneOnKeep` and pass `Owned` through.
fn keep_slot<'a>(slot: DisplaySlot<'a>, owned: bool) -> DisplaySlot<'a> {
    match slot {
        DisplaySlot::Borrowed(item) => DisplaySlot::Borrowed(item),
        DisplaySlot::CloneOnKeep(item) => {
            debug_assert!(owned, "CloneOnKeep slots only appear on the owned path");
            DisplaySlot::Owned(item.clone())
        }
        DisplaySlot::Owned(item) => DisplaySlot::Owned(item),
    }
}

fn rewrite_slot<'a>(
    slot: DisplaySlot<'a>,
    kind: protocol::items::InjectedContextKind,
) -> DisplaySlot<'a> {
    let mut item = match slot {
        DisplaySlot::Borrowed(_) => {
            unreachable!("borrowed slots never reach rewrite_slot; the probe sets needs_owned")
        }
        DisplaySlot::CloneOnKeep(item) => item.clone(),
        DisplaySlot::Owned(item) => item,
    };
    rewrite_injected_context_kind(&mut item, kind);
    DisplaySlot::Owned(item)
}

fn stage_collapse_boundaries<'a>(
    slots: Vec<DisplaySlot<'a>>,
    _owned: bool,
    _needs_owned: &mut bool,
) -> Vec<DisplaySlot<'a>> {
    // Duplicate compaction-boundary collapse is expressible per item: keep the
    // first occurrence, drop later ones, and substitute the newest payload.
    // `collapse_updated_injected_context_facts` clones only the boundary slots
    // it rewrites (one per unique id), so the borrowed fast path can run it
    // without deep-cloning the whole history. A thread whose every turn
    // re-records the same boundary (a normal shape) therefore stays on the
    // borrowed path instead of falling back to a full owned copy.
    collapse_updated_injected_context_facts(slots)
}

fn stage_insert_legacy_summary<'a>(
    mut slots: Vec<DisplaySlot<'a>>,
    _owned: bool,
    _needs_owned: &mut bool,
) -> Vec<DisplaySlot<'a>> {
    if slots
        .iter()
        .any(|slot| matches!(slot.item(), RolloutItem::Compacted(_)))
    {
        return slots;
    }
    let refs: Vec<&RolloutItem> = slots.iter().map(DisplaySlot::item).collect();
    let Some((insert_index, summary)) = compact_summary_from_response_item_prefix_refs(&refs)
    else {
        return slots;
    };
    // Materialize only the synthesized legacy-summary `Compacted` item in place;
    // every other slot keeps its borrowed (or already-owned) form. The owned
    // path inserts the identical item at the same index, so both paths hand the
    // same projection item sequence to the history builder.
    slots.insert(
        insert_index,
        DisplaySlot::Owned(RolloutItem::Compacted(CompactedItem {
            message: summary,
            replacement_history: None,
            visible_replacement_history_len: None,
        })),
    );
    slots
}

fn compaction_boundary_item_id(item: &RolloutItem) -> Option<String> {
    match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
            if matches!(
                &event.item,
                protocol::items::TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                })
            ) =>
        {
            Some(event.item.id())
        }
        _ => None,
    }
}

/// Test-only helper: returns the surviving references from a borrowed-mode
/// projection. The production borrowed path borrows from the live slot vector
/// instead, because it may hold owned (rewritten / synthesized) slots.
///
/// Only valid for inputs whose projection stays fully borrowed: any single-item
/// rewrite or legacy-summary insertion materializes an owned slot, which this
/// reference-returning helper cannot represent, so it panics on `Owned` slots.
#[cfg(test)]
fn slots_into_refs(slots: Vec<DisplaySlot<'_>>) -> Vec<&RolloutItem> {
    slots
        .into_iter()
        .map(|slot| match slot {
            DisplaySlot::Borrowed(item) | DisplaySlot::CloneOnKeep(item) => item,
            DisplaySlot::Owned(_) => {
                unreachable!("test borrowed projections only build borrowed slots")
            }
        })
        .collect()
}

fn slots_into_owned(slots: Vec<DisplaySlot<'_>>) -> Vec<RolloutItem> {
    slots
        .into_iter()
        .map(|slot| match slot {
            DisplaySlot::Owned(item) => item,
            DisplaySlot::CloneOnKeep(item) | DisplaySlot::Borrowed(item) => item.clone(),
        })
        .collect()
}

pub(crate) fn thread_id_for_display_projection(thread: &Thread) -> Option<ThreadId> {
    ThreadId::from_string(&thread.id).ok()
}

fn remove_ordinary_initialization_display_items(turns: &mut Vec<Turn>) {
    for turn in turns.iter_mut() {
        turn.items.retain(|item| {
            !matches!(
                item,
                ThreadItem::InjectedContext {
                    kind: Some(
                        protocol::items::InjectedContextKind::Initialization
                            | protocol::items::InjectedContextKind::InitializationTools
                    ),
                    ..
                }
            )
        });
    }
    turns.retain(|turn| !turn.items.is_empty() || matches!(turn.status, TurnStatus::InProgress));
}

fn rollout_item_matches_requested_thread(
    item: &RolloutItem,
    requested_thread_id: Option<ThreadId>,
) -> bool {
    let Some(requested_thread_id) = requested_thread_id else {
        return true;
    };
    match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => {
            event.thread_id == requested_thread_id
        }
        _ => true,
    }
}

fn normalize_injected_context_for_display(item: &mut RolloutItem) -> bool {
    match classify_injected_context_for_display(item) {
        DisplayContextDisposition::Keep => true,
        DisplayContextDisposition::Drop => false,
        DisplayContextDisposition::Rewrite(kind) => {
            rewrite_injected_context_kind(item, kind);
            true
        }
    }
}

fn compact_display_projection_rollout_items(
    rollout_items: &[RolloutItem],
    requested_thread_id: Option<ThreadId>,
) -> Vec<RolloutItem> {
    let slots = rollout_items.iter().map(DisplaySlot::CloneOnKeep).collect();
    slots_into_owned(project_display_slots(slots, requested_thread_id, true).slots)
}

fn compact_display_projection_owned_rollout_items(
    rollout_items: Vec<RolloutItem>,
    requested_thread_id: Option<ThreadId>,
) -> Vec<RolloutItem> {
    let slots = rollout_items.into_iter().map(DisplaySlot::Owned).collect();
    slots_into_owned(project_display_slots(slots, requested_thread_id, true).slots)
}

pub(crate) fn place_compaction_initialization_after_summary(turns: &mut [Turn]) {
    let mut ordinal = 0usize;
    let mut markers = Vec::new();
    let mut summaries = Vec::new();
    let mut contexts = Vec::new();
    for (turn_index, turn) in turns.iter().enumerate() {
        for (item_index, item) in turn.items.iter().enumerate() {
            match item {
                ThreadItem::ContextCompaction { id, .. } => {
                    markers.push((ordinal, id.clone()));
                }
                ThreadItem::AgentMessage { id, .. } if id.ends_with(":summary") => {
                    summaries.push((ordinal, turn_index, item_index, id.clone(), item.clone()));
                }
                ThreadItem::InjectedContext {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    injection_reason: Some(reason),
                    ..
                } if reason == "compaction" => {
                    contexts.push((ordinal, turn_index, item_index, item.clone()));
                }
                _ => {}
            }
            ordinal = ordinal.saturating_add(1);
        }
    }
    let mut placements: Vec<(usize, String, Vec<ThreadItem>)> = Vec::new();
    let mut moved_indexes: HashMap<usize, HashSet<usize>> = HashMap::new();
    for (context_ordinal, turn_index, item_index, item) in contexts {
        moved_indexes
            .entry(turn_index)
            .or_default()
            .insert(item_index);
        let prior_marker = markers
            .iter()
            .rev()
            .find(|(marker_ordinal, _)| *marker_ordinal < context_ordinal);
        let next_marker = markers
            .iter()
            .find(|(marker_ordinal, _)| *marker_ordinal > context_ordinal);
        let prior_marker_has_summary = prior_marker.is_some_and(|(marker_ordinal, marker_id)| {
            let summary_id = format!("{marker_id}:summary");
            summaries.iter().any(|(summary_ordinal, _, _, id, _)| {
                id == &summary_id
                    && *summary_ordinal > *marker_ordinal
                    && *summary_ordinal < context_ordinal
            })
        });
        let target_marker = if next_marker
            .is_some_and(|(marker_ordinal, _)| *marker_ordinal == context_ordinal + 1)
        {
            next_marker
        } else if prior_marker_has_summary {
            prior_marker
        } else {
            next_marker.or(prior_marker)
        };
        let Some((marker_ordinal, marker_id)) = target_marker else {
            continue;
        };
        let summary_id = format!("{marker_id}:summary");
        if !summaries.iter().any(|(_, _, _, id, _)| id == &summary_id) {
            continue;
        }
        if let Some((_, _, placed_contexts)) = placements
            .iter_mut()
            .find(|(_, existing_id, _)| existing_id == marker_id)
        {
            placed_contexts.clear();
            placed_contexts.push(item);
        } else {
            placements.push((*marker_ordinal, marker_id.clone(), vec![item]));
        }
    }
    for (_, marker_id, placed_contexts) in &mut placements {
        let summary_id = format!("{marker_id}:summary");
        let Some((_, turn_index, item_index, _, summary)) =
            summaries.iter().find(|(_, _, _, id, _)| id == &summary_id)
        else {
            placed_contexts.clear();
            continue;
        };
        moved_indexes
            .entry(*turn_index)
            .or_default()
            .insert(*item_index);
        placed_contexts.insert(0, summary.clone());
    }
    for (turn_index, indexes) in moved_indexes {
        turns[turn_index].items = turns[turn_index]
            .items
            .drain(..)
            .enumerate()
            .filter_map(|(index, item)| (!indexes.contains(&index)).then_some(item))
            .collect::<Vec<_>>()
            .into();
    }
    placements.sort_by_key(|(marker_ordinal, _, _)| *marker_ordinal);
    for (_, marker_id, placed_contexts) in placements {
        let Some((turn_index, marker_index)) =
            turns.iter().enumerate().find_map(|(turn_index, turn)| {
                turn.items.iter().position(|item| {
                        matches!(item, ThreadItem::ContextCompaction { id, .. } if id == &marker_id)
                    })
                    .map(|marker_index| (turn_index, marker_index))
            })
        else {
            continue;
        };
        if placed_contexts.len() != 2 {
            continue;
        }
        turns[turn_index]
            .items
            .splice(marker_index + 1..marker_index + 1, placed_contexts);
    }
}

pub(super) async fn recover_cold_read_compaction_fact(
    head_items: &[RolloutItem],
    rollout_path: &std::path::Path,
    requested_thread_id: ThreadId,
) -> std::io::Result<Option<RolloutItem>> {
    if head_items.iter().any(|item| {
        rollout_item_matches_requested_thread(item, Some(requested_thread_id))
            && is_compaction_boundary_rollout_fact(item)
    }) {
        return Ok(None);
    }
    let segment_paths = rollout::segment_paths_for_rollout(rollout_path)?;
    if segment_paths.len() <= 1 {
        return Ok(None);
    }
    let mut segment_items = Vec::with_capacity(segment_paths.len());
    for segment_path in segment_paths {
        let (items, _, _) = rollout::RolloutRecorder::load_rollout_items(&segment_path)
            .await
            .map_err(|err| {
                std::io::Error::new(
                    err.kind(),
                    format!(
                        "failed to read complete rollout lineage segment {}: {err}",
                        segment_path.display()
                    ),
                )
            })?;
        segment_items.push(items);
    }
    Ok(segment_items
        .into_iter()
        .rev()
        .flat_map(|items| items.into_iter().rev())
        .find(|item| {
            rollout_item_matches_requested_thread(item, Some(requested_thread_id))
                && is_compaction_boundary_rollout_fact(item)
        }))
}

pub(super) fn restore_cold_read_compaction_fact(thread: &mut Thread, compaction: &RolloutItem) {
    let mut normalized = compaction.clone();
    if !normalize_injected_context_for_display(&mut normalized) {
        return;
    }
    for (turn_id, item) in boundary_facts_from_rollout_items(std::slice::from_ref(&normalized)) {
        if thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .any(|candidate| candidate.id() == item.id())
        {
            continue;
        }
        thread.turns.insert(
            0,
            Turn {
                id: turn_id,
                items: vec![item].into(),
                items_view: TurnItemsView::Full,
                status: TurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                duration_ms: None,
            },
        );
    }
    merge_associated_compaction_tools(&mut thread.turns);
    prune_turns_to_latest_compaction_boundary(&mut thread.turns);
    place_compaction_initialization_after_summary(&mut thread.turns);
}

fn is_compaction_boundary_rollout_fact(item: &RolloutItem) -> bool {
    matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        ..
                    }
                ),
                ..
            },
        ))
    ) || matches!(
        item,
        RolloutItem::EventMsg(EventMsg::ItemCompleted(
            protocol::protocol::ItemCompletedEvent {
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        kind:
                            Some(protocol::items::InjectedContextKind::Initialization),
                        injection_reason: Some(reason),
                        ..
                    }
                ),
                ..
            },
        )) if reason == "compaction"
    )
}

fn merge_associated_compaction_tools(turns: &mut Vec<Turn>) {
    let boundary_ids = turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                ..
            } => Some(id.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    if boundary_ids.is_empty() {
        return;
    }

    let associated_tools = turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                sections,
                ..
            } => {
                let boundary_id = id.strip_suffix(":tools")?;
                let [section] = sections.as_slice() else {
                    return None;
                };
                (boundary_ids.contains(boundary_id)
                    && section.kind == "tools"
                    && section.id.as_deref() == Some(format!("{id}:0").as_str())
                    && section.order == Some(0)
                    && section.placement.as_deref() == Some("compactionBoundary"))
                .then(|| (boundary_id.to_string(), section.clone()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let embedded_tool_boundaries = turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .filter_map(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                sections,
                ..
            } if sections.iter().any(|section| section.kind == "tools") => Some(id.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>();

    for turn in turns.iter_mut() {
        turn.items.retain_mut(|item| match item {
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                sections,
                ..
            } => {
                if sections.iter().all(|section| section.kind != "tools")
                    && let Some(tool_section) = associated_tools.get(id)
                {
                    sections.push(tool_section.clone());
                }
                true
            }
            ThreadItem::InjectedContext {
                id,
                kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                ..
            } => !id.strip_suffix(":tools").is_some_and(|boundary_id| {
                associated_tools.contains_key(boundary_id)
                    || embedded_tool_boundaries.contains(boundary_id)
            }),
            _ => true,
        });
    }
    turns.retain(|turn| !turn.items.is_empty() || matches!(turn.status, TurnStatus::InProgress));
}

pub(crate) fn populate_projected_display_turns_from_rollout_items(
    thread: &mut Thread,
    rollout_items: &[RolloutItem],
) {
    let turns = match thread_id_for_display_projection(thread) {
        Some(thread_id) => {
            build_display_turns_from_rollout_items_for_thread(rollout_items, thread_id)
        }
        None => build_display_turns_from_rollout_items(rollout_items),
    };
    apply_projected_display_turns(thread, turns);
}

pub(crate) fn populate_projected_display_turns_from_owned_rollout_items(
    thread: &mut Thread,
    rollout_items: Vec<RolloutItem>,
) {
    let turns = match thread_id_for_display_projection(thread) {
        Some(thread_id) => {
            build_display_turns_from_owned_rollout_items_for_thread(rollout_items, thread_id)
        }
        None => build_display_turns_from_owned_rollout_items(rollout_items),
    };
    apply_projected_display_turns(thread, turns);
}

/// Projects turns from borrowed display items when no rewrite is required.
///
/// Returns false when the caller must fall back to the owned path.
pub(crate) fn populate_projected_display_turns_from_shared_rollout_items(
    thread: &mut Thread,
    rollout_items: &[&RolloutItem],
    requested_thread_id: Option<ThreadId>,
) -> bool {
    match build_display_turns_from_borrowed_rollout_items(rollout_items, requested_thread_id) {
        Some(turns) => {
            apply_projected_display_turns(thread, turns);
            true
        }
        None => false,
    }
}

pub(crate) fn restore_legacy_init_context_display_fact(
    thread: &mut Thread,
    facts: &[thread_service::legacy_init_context::LegacyInitContextDisplayFact],
    effective_id: Option<&str>,
    effective_from_turn_id: Option<&str>,
) {
    let (Some(effective_id), Some(effective_from_turn_id)) = (effective_id, effective_from_turn_id)
    else {
        return;
    };
    let Some(fact) = facts
        .iter()
        .find(|fact| fact.item.id == effective_id && fact.turn_id == effective_from_turn_id)
    else {
        return;
    };
    if thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .any(|item| {
            matches!(
                item,
                ThreadItem::InjectedContext { id, .. } if id == effective_id
            )
        })
    {
        return;
    }
    let context = &fact.item;
    let item = ThreadItem::InjectedContext {
        id: context.id.clone(),
        kind: context.kind.clone(),
        injection_reason: context.injection_reason.clone(),
        title: context.title.clone(),
        preview: context.preview.clone(),
        sections: context
            .sections
            .iter()
            .map(|section| app_server_protocol::InjectedContextSection {
                id: section.id.clone(),
                kind: section.kind.clone(),
                channel: section.channel.clone(),
                placement: section.placement.clone(),
                order: section.order,
                label: section.label.clone(),
                text: section.text.clone(),
                structured: section.structured.clone(),
            })
            .collect(),
    };
    if let Some(turn) = thread.turns.iter_mut().find(|turn| turn.id == fact.turn_id) {
        turn.items.insert(0, item);
        turn.items_view = TurnItemsView::Full;
        return;
    }
    thread.turns.insert(
        0,
        Turn {
            id: fact.turn_id.clone(),
            items: vec![item].into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        },
    );
}

/// Project the display item for the thread's current (effective) initialization
/// context from durable rollout facts.
///
/// Ordinary initialization items are filtered out of the display turn
/// projection, so a thread whose effective init context never reached a
/// compaction boundary has an `effectiveInitContext.id` that no projected turn
/// carries. Clients resolve the Init Context inspector by that id, so the one
/// effective initialization item must be restored into the turns.
pub(crate) fn effective_init_context_display_item(
    items: &[&RolloutItem],
    effective_id: &str,
) -> Option<ThreadItem> {
    let is_effective_initialization = |context: &protocol::items::InjectedContextItem| {
        context.id == effective_id
            && matches!(
                context.kind,
                Some(protocol::items::InjectedContextKind::Initialization)
            )
            && context.injection_reason.as_deref() != Some("compaction")
    };
    // Newest durable full payload wins: a later ItemCompleted carries the same
    // identity with additional sections.
    if let Some(context) = items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) => match &event.item {
            protocol::items::TurnItem::InjectedContext(context)
                if is_effective_initialization(context) && !context.sections.is_empty() =>
            {
                Some(context)
            }
            _ => None,
        },
        _ => None,
    }) {
        return Some(thread_item_from_injected_context(context));
    }
    items.iter().rev().find_map(|item| match item {
        RolloutItem::TurnContext(context) => {
            let prepared = context
                .init_context_snapshot
                .as_ref()
                .and_then(|snapshot| snapshot.prepared_display_item.as_ref())?;
            (is_effective_initialization(prepared) && !prepared.sections.is_empty())
                .then(|| thread_item_from_injected_context(prepared))
        }
        _ => None,
    })
}

fn thread_item_from_injected_context(context: &protocol::items::InjectedContextItem) -> ThreadItem {
    ThreadItem::InjectedContext {
        id: context.id.clone(),
        kind: context.kind.clone(),
        injection_reason: context.injection_reason.clone(),
        title: context.title.clone(),
        preview: context.preview.clone(),
        sections: context
            .sections
            .iter()
            .map(|section| app_server_protocol::InjectedContextSection {
                id: section.id.clone(),
                kind: section.kind.clone(),
                channel: section.channel.clone(),
                placement: section.placement.clone(),
                order: section.order,
                label: section.label.clone(),
                text: section.text.clone(),
                structured: section.structured.clone(),
            })
            .collect(),
    }
}

/// Put the effective initialization item back into the display turns so the
/// `effectiveInitContext.id` reported by `thread/read` resolves to a snapshot.
///
/// Idempotent: a thread whose effective context is already displayed (for
/// example a compaction boundary) is left untouched.
pub(crate) fn restore_effective_init_context_display_fact(
    thread: &mut Thread,
    item: ThreadItem,
    effective_id: &str,
    effective_from_turn_id: &str,
) {
    if thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .any(|candidate| {
            matches!(
                candidate,
                ThreadItem::InjectedContext { id, .. } if id == effective_id
            )
        })
    {
        return;
    }
    if let Some(turn) = thread
        .turns
        .iter_mut()
        .find(|turn| turn.id == effective_from_turn_id)
    {
        turn.items.insert(0, item);
        turn.items_view = TurnItemsView::Full;
        return;
    }
    thread.turns.insert(
        0,
        Turn {
            id: effective_from_turn_id.to_string(),
            items: vec![item].into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        },
    );
}

fn apply_projected_display_turns(thread: &mut Thread, turns: Vec<Turn>) {
    thread.turns = turns;
    apply_runtime_activity_items_from_projected_turns(thread);
    prune_turns_to_latest_compaction_boundary(&mut thread.turns);
    place_compaction_initialization_after_summary(&mut thread.turns);
}

/// Stage B: keep each compaction boundary's first position but its newest
/// payload. Two passes: build the newest payload per id, then emit in order,
/// dropping later duplicates.
///
/// This is the single implementation for both the owned and the borrowed path.
/// In borrowed mode it clones only the kept boundary slots and the one newest
/// payload it substitutes per id; every other slot keeps its original
/// ownership. That is what lets the borrowed fast path collapse duplicate
/// boundaries without deep-cloning the whole history.
fn collapse_updated_injected_context_facts<'a>(
    slots: Vec<DisplaySlot<'a>>,
) -> Vec<DisplaySlot<'a>> {
    // Count how many times each boundary id occurs first (no payload clone).
    let mut occurrences_by_id: HashMap<String, usize> = HashMap::new();
    for slot in slots.iter().rev() {
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = slot.item()
            && matches!(
                &event.item,
                protocol::items::TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                })
            )
        {
            *occurrences_by_id.entry(event.item.id()).or_insert(0) += 1;
        }
    }
    // Only duplicate ids need a substitute payload: a lone boundary is already
    // its own newest payload, so we never deep-clone it here. For each repeated
    // id, record the newest payload once (the first occurrence seen iterating in
    // reverse).
    let mut latest_item_by_id: HashMap<String, protocol::items::TurnItem> = HashMap::new();
    for slot in slots.iter().rev() {
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = slot.item()
            && matches!(
                &event.item,
                protocol::items::TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                })
            )
        {
            let id = event.item.id();
            if occurrences_by_id.get(&id).copied().unwrap_or(0) > 1 {
                latest_item_by_id
                    .entry(id)
                    .or_insert_with(|| event.item.clone());
            }
        }
    }
    let mut emitted = HashSet::new();
    slots
        .into_iter()
        .filter_map(|slot| {
            let Some(id) = compaction_boundary_item_id(slot.item()) else {
                return Some(slot);
            };
            if !emitted.insert(id.clone()) {
                return None;
            }
            // A boundary id that appears only once is already the newest
            // payload at its (only) position: keep the slot untouched.
            if occurrences_by_id.get(&id).copied().unwrap_or(0) <= 1 {
                return Some(slot);
            }
            let Some(latest_item) = latest_item_by_id.get(&id) else {
                return Some(slot);
            };
            let mut item = match slot {
                DisplaySlot::Owned(item) => item,
                DisplaySlot::CloneOnKeep(item) | DisplaySlot::Borrowed(item) => item.clone(),
            };
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.item = latest_item.clone();
            }
            Some(DisplaySlot::Owned(item))
        })
        .collect()
}

/// Test-only reference: the original full-owned collapse algorithm (forward
/// iteration, newest payload per id collected by overwrite). Kept verbatim so a
/// parity test can prove the optimized local-clone collapse produces the exact
/// same `Vec<Turn>`, rather than comparing the new code against itself.
#[cfg(test)]
fn collapse_updated_injected_context_facts_legacy<'a>(
    slots: Vec<DisplaySlot<'a>>,
) -> Vec<DisplaySlot<'a>> {
    let latest_item_by_id = slots
        .iter()
        .filter_map(|slot| match slot.item() {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event))
                if matches!(
                    &event.item,
                    protocol::items::TurnItem::InjectedContext(
                        protocol::items::InjectedContextItem {
                            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                            ..
                        }
                    )
                ) =>
            {
                Some((event.item.id(), event.item.clone()))
            }
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let mut emitted = HashSet::new();
    slots
        .into_iter()
        .filter_map(|slot| {
            let Some(id) = compaction_boundary_item_id(slot.item()) else {
                return Some(slot);
            };
            if !emitted.insert(id.clone()) {
                return None;
            }
            let Some(latest_item) = latest_item_by_id.get(&id) else {
                return Some(slot);
            };
            let mut item = match slot {
                DisplaySlot::Owned(item) => item,
                DisplaySlot::CloneOnKeep(item) | DisplaySlot::Borrowed(item) => item.clone(),
            };
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.item = latest_item.clone();
            }
            Some(DisplaySlot::Owned(item))
        })
        .collect()
}

/// Test-only: the original full-owned projection pipeline (filter/normalize →
/// legacy collapse → legacy-summary insertion), all in owned mode. Produces the
/// pre-optimization `Vec<Turn>` for parity comparison.
#[cfg(test)]
fn build_display_turns_from_owned_rollout_items_for_thread_legacy(
    rollout_items: Vec<RolloutItem>,
    thread_id: ThreadId,
) -> Vec<Turn> {
    let slots = rollout_items.into_iter().map(DisplaySlot::Owned).collect();
    let mut needs_owned = false;
    let slots = stage_filter_normalize(slots, Some(thread_id), true, &mut needs_owned);
    let slots = collapse_updated_injected_context_facts_legacy(slots);
    let slots = stage_insert_legacy_summary(slots, true, &mut needs_owned);
    let owned = slots_into_owned(slots);
    let mut turns = thread_history::build_turns_from_rollout_items(&owned);
    merge_associated_compaction_tools(&mut turns);
    turns
}

fn compact_summary_from_response_item_prefix_refs(
    items: &[&RolloutItem],
) -> Option<(usize, String)> {
    let context_compacted_index = items
        .iter()
        .position(|item| matches!(item, RolloutItem::EventMsg(EventMsg::ContextCompacted(_))))?;
    let prefix = &items[..context_compacted_index];
    let (summary_index, summary_item) = prefix
        .iter()
        .enumerate()
        .find(|(_, item)| !matches!(item, RolloutItem::SessionMeta(_)))?;
    let RolloutItem::ResponseItem(summary_response_item) = summary_item else {
        return None;
    };
    let summary = assistant_response_message_text(summary_response_item)?;
    let has_compact_context_suffix = prefix[summary_index + 1..].iter().any(|item| {
        matches!(item, RolloutItem::TurnContext(_))
            || matches!(
                item,
                RolloutItem::ResponseItem(ResponseItem::Message { role, .. })
                    if role != "assistant"
            )
    });
    has_compact_context_suffix.then_some((context_compacted_index, summary))
}

fn assistant_response_message_text(item: &ResponseItem) -> Option<String> {
    let ResponseItem::Message { role, content, .. } = item else {
        return None;
    };
    if role != "assistant" {
        return None;
    }

    let text = content
        .iter()
        .filter_map(|item| match item {
            ContentItem::OutputText { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n");
    let text = text.trim();
    if is_legacy_structured_assistant_message_text(text) {
        return None;
    }
    (!text.is_empty()).then(|| text.to_string())
}

fn restore_persisted_flat_compaction_display_turns(thread: &mut Thread, persisted_turns: &[Turn]) {
    for (persisted_index, persisted_turn) in persisted_turns.iter().enumerate() {
        let compact_items = flat_compaction_display_items_for_turn(persisted_turn);
        if compact_items.is_empty() {
            continue;
        }

        if let Some(live_turn) = thread
            .turns
            .iter_mut()
            .find(|turn| turn.id == persisted_turn.id)
        {
            remove_unmatched_marker_only_compactions(live_turn, &compact_items);
            let mut insert_index = live_turn
                .items
                .iter()
                .position(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
                .unwrap_or(0);
            insert_persisted_items(live_turn, &compact_items, &mut insert_index);
            live_turn.items_view = TurnItemsView::Full;
            continue;
        }

        let mut compact_turn = persisted_turn.clone();
        compact_turn.items = compact_items.into();
        compact_turn.items_view = TurnItemsView::Full;
        thread
            .turns
            .insert(persisted_index.min(thread.turns.len()), compact_turn);
    }
}

fn remove_unmatched_marker_only_compactions(live_turn: &mut Turn, compact_items: &[ThreadItem]) {
    if matches!(live_turn.status, TurnStatus::InProgress) {
        return;
    }

    let persisted_compaction_ids = compact_items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::ContextCompaction { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect::<HashSet<_>>();
    let live_summary_ids = live_turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { id, .. } => Some(id.clone()),
            _ => None,
        })
        .collect::<HashSet<_>>();

    let mut index = 0;
    while index < live_turn.items.len() {
        let should_remove = match &live_turn.items[index] {
            ThreadItem::ContextCompaction { id, summary, .. }
                if !persisted_compaction_ids.contains(id.as_str()) =>
            {
                let summary_id = format!("{id}:summary");
                summary.is_none() && !live_summary_ids.contains(summary_id.as_str())
            }
            _ => false,
        };
        if should_remove {
            live_turn.items.remove(index);
        } else {
            index += 1;
        }
    }
}

fn flat_compaction_display_items_for_turn(turn: &Turn) -> Vec<ThreadItem> {
    let summary_items = turn
        .items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::AgentMessage { id, .. } => id
                .strip_suffix(":summary")
                .map(|compaction_id| (compaction_id, item)),
            _ => None,
        })
        .collect::<HashMap<_, _>>();
    let mut items = Vec::new();
    for item in &turn.items {
        let ThreadItem::ContextCompaction { id, .. } = item else {
            continue;
        };
        items.push(item.clone());
        if let Some(summary_item) = summary_items.get(id.as_str()) {
            items.push((*summary_item).clone());
        }
    }
    items
}

fn restore_persisted_injected_context_turns(thread: &mut Thread, persisted_turns: &[Turn]) {
    for (persisted_index, persisted_turn) in persisted_turns.iter().enumerate() {
        let persisted_injected_items: Vec<_> = persisted_turn
            .items
            .iter()
            .filter(|item| matches!(item, ThreadItem::InjectedContext { .. }))
            .cloned()
            .collect();
        if persisted_injected_items.is_empty() {
            continue;
        }

        if let Some(live_turn) = thread
            .turns
            .iter_mut()
            .find(|turn| turn.id == persisted_turn.id)
        {
            restore_persisted_injected_context_items(
                live_turn,
                persisted_turn,
                &persisted_injected_items,
            );
            continue;
        }

        let mut injected_context_turn = persisted_turn.clone();
        injected_context_turn.items = persisted_injected_items.into();
        injected_context_turn.items_view = TurnItemsView::Full;
        thread.turns.insert(
            persisted_index.min(thread.turns.len()),
            injected_context_turn,
        );
    }
}

fn insert_persisted_items(
    live_turn: &mut Turn,
    persisted_items: &[ThreadItem],
    insert_index: &mut usize,
) {
    for persisted_item in persisted_items {
        let persisted_id = persisted_item.id().to_string();
        if let Some(existing_index) = live_turn
            .items
            .iter()
            .position(|item| item.id() == persisted_id)
        {
            live_turn.items[existing_index] = persisted_item.clone();
            *insert_index = (*insert_index).max(existing_index + 1);
        } else {
            live_turn
                .items
                .insert(*insert_index, persisted_item.clone());
            *insert_index += 1;
        }
    }
}

pub(super) fn apply_runtime_activity_items_from_projected_turns(thread: &mut Thread) {
    let projected_turns = std::mem::take(&mut thread.turns);
    let mut ordinary_turns = Vec::with_capacity(projected_turns.len());
    let mut subscription_items = Vec::new();
    let mut command_items = Vec::new();
    let mut saw_subscription = false;
    let mut saw_command = false;

    for turn in projected_turns {
        match turn.id.as_str() {
            "active-subscriptions" => {
                saw_subscription = true;
                subscription_items.extend(turn.items);
            }
            "active-commands" => {
                saw_command = true;
                command_items.extend(turn.items);
            }
            _ => ordinary_turns.push(turn),
        }
    }

    thread.turns = ordinary_turns;
    if saw_subscription {
        thread.active_subscription_items = Some(subscription_items);
    }
    if saw_command {
        thread.active_command_items = Some(command_items);
    }
    reconcile_command_execution_exit_notifications(thread);
}

pub(super) fn apply_active_command_items_from_projected_thread(thread: &mut Thread) {
    let mut seen = HashSet::new();
    let active_command_items = thread
        .turns
        .iter()
        .flat_map(|turn| turn.items.iter())
        .chain(
            thread
                .active_command_items
                .iter()
                .flat_map(|items| items.iter()),
        )
        .filter_map(|item| {
            if matches!(
                item,
                ThreadItem::CommandExecution {
                    status: CommandExecutionStatus::InProgress,
                    ..
                }
            ) && seen.insert(item.id().to_string())
            {
                Some(item.clone())
            } else {
                None
            }
        })
        .collect();
    thread.active_command_items = Some(active_command_items);
    reconcile_command_execution_exit_notifications(thread);
}

fn reconcile_command_execution_exit_notifications(thread: &mut Thread) -> HashSet<String> {
    let exit_notifications = command_execution_exit_notifications_from_turns(&thread.turns);
    let exited_command_item_ids = exit_notifications.keys().cloned().collect::<HashSet<_>>();
    if !exit_notifications.is_empty() {
        for turn in &mut thread.turns {
            // `turn.items` is copy-on-write. Probe read-only first so turns
            // whose commands already match the exit notification keep sharing
            // the cached item vector instead of cloning it on `&mut`.
            if !turn_needs_command_exit_reconcile(turn, &exit_notifications) {
                continue;
            }
            reconcile_turn_command_execution_exit_notifications(turn, &exit_notifications);
        }
    }
    prune_completed_active_command_items(thread, &exited_command_item_ids);
    exited_command_item_ids
}

fn command_execution_exit_notifications_from_turns(
    turns: &[Turn],
) -> HashMap<String, (Option<String>, Option<i32>)> {
    let mut exit_notifications = HashMap::new();
    for turn in turns {
        exit_notifications.extend(command_execution_exit_notifications_from_turn(turn));
    }
    exit_notifications
}

fn command_execution_exit_notifications_from_turn(
    turn: &Turn,
) -> HashMap<String, (Option<String>, Option<i32>)> {
    turn.items
        .iter()
        .filter_map(|item| match item {
            ThreadItem::CommandExecutionNotification {
                command_item_id,
                kind: CommandExecutionNotificationKind::Exit,
                output,
                exit_code,
                ..
            } => Some((command_item_id.clone(), (output.clone(), *exit_code))),
            _ => None,
        })
        .collect()
}

fn reconcile_turn_command_execution_exit_notifications(
    turn: &mut Turn,
    exit_notifications: &HashMap<String, (Option<String>, Option<i32>)>,
) {
    if exit_notifications.is_empty() {
        return;
    }

    for item in &mut turn.items {
        let ThreadItem::CommandExecution {
            id,
            status,
            aggregated_output,
            exit_code: command_exit_code,
            ..
        } = item
        else {
            continue;
        };
        if let Some((output, exit_code)) = exit_notifications.get(id) {
            *status = command_status_from_exit_code(*exit_code);
            *command_exit_code = *exit_code;
            if aggregated_output.is_none() {
                *aggregated_output = output.clone();
            }
        }
    }
}

/// Whether reconciling `exit_notifications` would actually change any item in
/// `turn`. Keeps the common no-op case off the copy-on-write `DerefMut` path.
fn turn_needs_command_exit_reconcile(
    turn: &Turn,
    exit_notifications: &HashMap<String, (Option<String>, Option<i32>)>,
) -> bool {
    turn.items.iter().any(|item| {
        let ThreadItem::CommandExecution {
            id,
            status,
            aggregated_output,
            exit_code: command_exit_code,
            ..
        } = item
        else {
            return false;
        };
        let Some((output, exit_code)) = exit_notifications.get(id) else {
            return false;
        };
        *status != command_status_from_exit_code(*exit_code)
            || *command_exit_code != *exit_code
            || (aggregated_output.is_none() && output.is_some())
    })
}

fn command_status_from_exit_code(exit_code: Option<i32>) -> CommandExecutionStatus {
    match exit_code {
        Some(0) | None => CommandExecutionStatus::Completed,
        Some(_) => CommandExecutionStatus::Failed,
    }
}

fn prune_completed_active_command_items(
    thread: &mut Thread,
    exited_command_item_ids: &HashSet<String>,
) {
    let Some(active_command_items) = thread.active_command_items.as_mut() else {
        return;
    };
    active_command_items.retain(|item| {
        matches!(
            item,
            ThreadItem::CommandExecution {
                id,
                status: CommandExecutionStatus::InProgress,
                ..
            } if !exited_command_item_ids.contains(id)
        )
    });
}

fn apply_runtime_activity_items_from_turns(thread: &mut Thread, persisted_turns: &[Turn]) {
    let has_subscription_activity_turn = persisted_turns.iter().any(is_active_subscriptions_turn);
    let has_command_activity_turn = persisted_turns.iter().any(is_active_commands_turn);
    let subscription_items = persisted_turns
        .iter()
        .filter(|turn| is_active_subscriptions_turn(turn))
        .flat_map(|turn| turn.items.iter().cloned())
        .collect::<Vec<_>>();
    let command_items = persisted_turns
        .iter()
        .filter(|turn| is_active_commands_turn(turn))
        .flat_map(|turn| turn.items.iter().cloned())
        .collect::<Vec<_>>();
    thread
        .turns
        .retain(|turn| !is_active_subscriptions_turn(turn) && !is_active_commands_turn(turn));
    if has_subscription_activity_turn {
        thread.active_subscription_items = Some(subscription_items);
    }
    if has_command_activity_turn {
        thread.active_command_items = Some(command_items);
    }
    reconcile_command_execution_exit_notifications(thread);
}

pub(super) fn is_active_subscriptions_turn(turn: &Turn) -> bool {
    turn.id == "active-subscriptions"
}

/// The `active_subscription_items` display set was derived exclusively from
/// schedule builtin calls. Schedule now lives in the client-owned
/// `morpheus_browser` MCP server, so this projection no longer produces items.
/// The field is retained for wire compatibility.
pub(super) fn active_subscription_items_from_rollout_items(
    _active_subscriptions: &[PersistedSubscription],
    _rollout_items: &[&RolloutItem],
) -> Vec<ThreadItem> {
    Vec::new()
}

pub(super) fn is_active_commands_turn(turn: &Turn) -> bool {
    turn.id == "active-commands"
}

fn restore_persisted_injected_context_items(
    live_turn: &mut Turn,
    persisted_turn: &Turn,
    persisted_injected_items: &[ThreadItem],
) {
    let mut injected_insert_index = live_turn
        .items
        .iter()
        .position(|item| !matches!(item, ThreadItem::InjectedContext { .. }))
        .unwrap_or(live_turn.items.len());

    for persisted_item in persisted_injected_items {
        let persisted_id = persisted_item.id().to_string();
        if let Some(existing_index) = live_turn
            .items
            .iter()
            .position(|item| item.id() == persisted_id)
        {
            live_turn.items[existing_index] = persisted_item.clone();
            injected_insert_index = injected_insert_index.max(existing_index + 1);
        } else {
            if let Some(relative_index) =
                persisted_relative_insert_index(live_turn, persisted_turn, &persisted_id)
            {
                injected_insert_index = injected_insert_index.max(relative_index);
            }
            live_turn
                .items
                .insert(injected_insert_index, persisted_item.clone());
            injected_insert_index += 1;
        }
    }

    if live_turn
        .items
        .iter()
        .any(|item| matches!(item, ThreadItem::InjectedContext { .. }))
    {
        live_turn.items_view = TurnItemsView::Full;
    }
}

fn persisted_relative_insert_index(
    live_turn: &Turn,
    persisted_turn: &Turn,
    persisted_id: &str,
) -> Option<usize> {
    let persisted_index = persisted_turn
        .items
        .iter()
        .position(|item| item.id() == persisted_id)?;

    persisted_turn.items[..persisted_index]
        .iter()
        .rev()
        .find_map(|prior_persisted_item| {
            live_turn
                .items
                .iter()
                .position(|live_item| live_item.id() == prior_persisted_item.id())
                .map(|prior_live_index| prior_live_index + 1)
        })
}

#[cfg(test)]
mod restore_persisted_injected_context_turns_tests {
    use super::*;
    use app_server_protocol::DynamicToolCallStatus;
    use app_server_protocol::InjectedContextSection;
    use app_server_protocol::SessionSource;
    use protocol::ThreadId;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::ContextCompactedEvent;
    use protocol::protocol::ErrorEvent;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::ItemStartedEvent;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::TurnCompleteEvent;
    use protocol::protocol::TurnStartedEvent;
    use utils_absolute_path::test_support::PathBufExt;

    fn thread_with_turns(turns: Vec<Turn>) -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns,
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    #[test]
    fn cold_fork_cache_uses_parent_compact_prefix_before_display_filtering() {
        let parent = ThreadId::new();
        let fork = ThreadId::new();
        let empty = protocol::protocol::CacheUsageSnapshot {
            epoch_id: "parent-boundary".into(),
            reported_requests: "0".into(),
            ended_requests: Some("0".into()),
            result: protocol::protocol::CacheUsageResult::Empty,
            reported_usage: None,
            generation: None,
        };
        let known = protocol::protocol::CacheUsageSnapshot {
            epoch_id: "parent-boundary".into(),
            reported_requests: "1".into(),
            ended_requests: Some("1".into()),
            reported_usage: None,
            generation: None,
            result: protocol::protocol::CacheUsageResult::Known {
                input_tokens: "100".into(),
                cached_input_tokens: "50".into(),
            },
        };
        let cache_record = |snapshot, settled| {
            RolloutItem::EventMsg(EventMsg::TokenCount(protocol::protocol::TokenCountEvent {
                info: None,
                rate_limits: None,
                cache_usage: Some(protocol::protocol::CacheUsageCheckpoint {
                    snapshot,
                    turn_id: Some("parent-turn".into()),
                    settled,
                }),
            }))
        };
        let mut prefix = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "parent compact".into(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: parent,
                turn_id: "parent-turn".into(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: "parent-boundary".into(),
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        injection_reason: Some("compaction".into()),
                        title: "Compaction Boundary".into(),
                        preview: String::new(),
                        sections: Vec::new(),
                    },
                ),
                completed_at_ms: 1,
            })),
            cache_record(empty, false),
        ];
        let mut cut = thread_with_turns(Vec::new());
        cut.id = fork.to_string();
        restore_persisted_display_turns_from_rollout_items(&mut cut, &prefix);
        assert!(matches!(
            cut.cache_usage.unwrap().result,
            protocol::protocol::CacheUsageResult::Unknown { .. },
        ));
        prefix.push(cache_record(known.clone(), true));
        let mut cold = thread_with_turns(Vec::new());
        cold.id = fork.to_string();
        restore_persisted_display_turns_from_rollout_items(&mut cold, &prefix);
        assert_eq!(cold.cache_usage, Some(known.clone()));
        assert_eq!(
            thread_service::cache_usage_from_rollout(&fork.to_string(), &prefix),
            known,
        );
        // Re-delivery of the same compact boundary cannot reset later counts.
        let repeated = prefix[..3].to_vec();
        prefix.extend(repeated);
        restore_persisted_display_turns_from_rollout_items(&mut cold, &prefix);
        assert_eq!(cold.cache_usage, Some(known));
    }

    fn injected_context_item(id: &str, text: &str) -> ThreadItem {
        injected_context_item_with_label(id, "Instructions", text)
    }

    fn injected_context_item_with_label(id: &str, label: &str, text: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.to_string(),
            kind: None,
            injection_reason: None,
            title: "Init Context".to_string(),
            preview: "Init Context".to_string(),
            sections: vec![InjectedContextSection {
                id: None,
                kind: "other".to_string(),
                channel: None,
                placement: None,
                order: None,
                label: label.to_string(),
                text: text.to_string(),
                structured: None,
            }],
        }
    }

    fn initialization_tools_item(id: &str, text: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.to_string(),
            kind: Some(protocol::items::InjectedContextKind::InitializationTools),
            injection_reason: None,
            title: "Initialization Tools".to_string(),
            preview: "tool specifications captured at initialization".to_string(),
            sections: vec![InjectedContextSection {
                id: None,
                kind: "tools".to_string(),
                channel: None,
                placement: None,
                order: None,
                label: "Tools".to_string(),
                text: text.to_string(),
                structured: None,
            }],
        }
    }

    fn agent_message_item(id: &str, text: &str) -> ThreadItem {
        ThreadItem::AgentMessage {
            id: id.to_string(),
            text: text.to_string(),
            phase: None,
            memory_citation: None,
            created_at_ms: None,
        }
    }

    fn context_compaction_item(id: &str) -> ThreadItem {
        ThreadItem::ContextCompaction {
            id: id.to_string(),
            summary: None,
            created_at_ms: None,
        }
    }

    fn compact_initialization_item(id: &str) -> ThreadItem {
        ThreadItem::InjectedContext {
            id: id.to_string(),
            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
            injection_reason: Some("compaction".to_string()),
            title: "Initialization Context".to_string(),
            preview: String::new(),
            sections: Vec::new(),
        }
    }

    fn completed_context(
        id: &str,
        kind: protocol::items::InjectedContextKind,
        sections: Vec<protocol::items::InjectedContextSection>,
    ) -> RolloutItem {
        completed_context_for_thread(ThreadId::new(), id, kind, sections)
    }

    fn completed_context_for_thread(
        thread_id: ThreadId,
        id: &str,
        kind: protocol::items::InjectedContextKind,
        sections: Vec<protocol::items::InjectedContextSection>,
    ) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-compact".to_string(),
            item: protocol::items::TurnItem::InjectedContext(
                protocol::items::InjectedContextItem {
                    id: id.to_string(),
                    kind: Some(kind),
                    injection_reason: Some("compaction".to_string()),
                    title: "Compaction Boundary".to_string(),
                    preview: String::new(),
                    sections,
                },
            ),
            completed_at_ms: 1,
        }))
    }

    fn completed_user_for_thread(thread_id: ThreadId, id: &str, text: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-message".to_string(),
            item: protocol::items::TurnItem::UserMessage(protocol::items::UserMessageItem {
                id: id.to_string(),
                content: vec![protocol::user_input::UserInput::Text {
                    text: text.to_string(),
                    text_elements: Vec::new(),
                }],
                model_input_provenance: Some(protocol::items::ModelInputProvenance {
                    segments: Vec::new(),
                }),
            }),
            completed_at_ms: 1,
        }))
    }

    fn completed_agent_for_thread(thread_id: ThreadId, id: &str, text: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id,
            turn_id: "turn-message".to_string(),
            item: protocol::items::TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                id: id.to_string(),
                content: vec![protocol::items::AgentMessageContent::Text {
                    text: text.to_string(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 1,
        }))
    }

    #[test]
    fn requested_thread_projection_excludes_all_foreign_typed_items() {
        let parent_thread_id = ThreadId::new();
        let child_thread_id = ThreadId::new();
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "shared compact summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_user_for_thread(parent_thread_id, "parent-user", "parent question"),
            completed_agent_for_thread(parent_thread_id, "parent-agent", "parent answer"),
            completed_user_for_thread(child_thread_id, "child-user", "child question"),
            completed_agent_for_thread(child_thread_id, "child-agent", "child answer"),
            completed_context_for_thread(
                parent_thread_id,
                "parent-context",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_context_for_thread(
                child_thread_id,
                "child-context",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];

        let parent_turns =
            build_display_turns_from_rollout_items_for_thread(&rollout_items, parent_thread_id);
        let child_turns =
            build_display_turns_from_rollout_items_for_thread(&rollout_items, child_thread_id);
        let item_ids = |turns: &[Turn]| {
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .map(|item| item.id().to_string())
                .collect::<HashSet<_>>()
        };

        let parent_ids = item_ids(&parent_turns);
        let child_ids = item_ids(&child_turns);
        assert!(parent_ids.contains("parent-user"));
        assert!(parent_ids.contains("parent-agent"));
        assert!(parent_ids.contains("parent-context"));
        assert!(!parent_ids.contains("child-user"));
        assert!(!parent_ids.contains("child-agent"));
        assert!(!parent_ids.contains("child-context"));
        assert!(child_ids.contains("child-user"));
        assert!(child_ids.contains("child-agent"));
        assert!(child_ids.contains("child-context"));
        assert!(!child_ids.contains("parent-user"));
        assert!(!child_ids.contains("parent-agent"));
        assert!(!child_ids.contains("parent-context"));
    }

    #[test]
    fn display_projection_drops_ordinary_initialization_context() {
        let thread_id = ThreadId::new();
        let mut ordinary = completed_context_for_thread(
            thread_id,
            "ordinary-init",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut ordinary
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("initialization".to_string());
        }
        let rollout_items = vec![ordinary];

        let turns = build_display_turns_from_rollout_items_for_thread(&rollout_items, thread_id);

        assert!(turns.iter().all(|turn| {
            turn.items
                .iter()
                .all(|item| !matches!(item, ThreadItem::InjectedContext { .. }))
        }));
    }

    fn write_rollout_segment(path: &std::path::Path, items: &[RolloutItem]) {
        let body = items
            .iter()
            .cloned()
            .map(|item| {
                serde_json::to_string(&protocol::protocol::RolloutLine {
                    timestamp: "2026-10-27T00:00:00Z".to_string(),
                    item,
                })
                .expect("serialize rollout line")
            })
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(path, format!("{body}\n")).expect("write rollout segment");
    }

    fn write_segment_manifest(head: &std::path::Path, segments: &[&std::path::Path]) {
        let manifest_path = rollout::segment_manifest_path_for_rollout(head);
        std::fs::write(
            manifest_path,
            serde_json::json!({
                "version": 1,
                "thread_id": "00000000-0000-0000-0000-000000000000",
                "head": head.file_name().expect("head name").to_string_lossy(),
                "segments": segments
                    .iter()
                    .map(|path| path.file_name().expect("segment name").to_string_lossy())
                    .collect::<Vec<_>>(),
                "updated_at": "2026-10-27T00:00:00Z"
            })
            .to_string(),
        )
        .expect("write segment manifest");
    }

    #[tokio::test]
    async fn cold_read_recovers_nearest_lineage_compaction_once() {
        let thread_id = ThreadId::new();
        let temp = tempfile::tempdir().expect("tempdir");
        let base = temp.path().join("rollout.jsonl");
        let middle = temp.path().join("rollout.compact-000001.jsonl");
        let head = temp.path().join("rollout.compact-000002.jsonl");
        write_rollout_segment(
            &base,
            &[completed_context_for_thread(
                thread_id,
                "init-old",
                protocol::items::InjectedContextKind::Initialization,
                Vec::new(),
            )],
        );
        write_rollout_segment(
            &middle,
            &[
                completed_context_for_thread(
                    thread_id,
                    "init-nearest",
                    protocol::items::InjectedContextKind::Initialization,
                    Vec::new(),
                ),
                completed_context_for_thread(
                    thread_id,
                    "init-nearest:tools",
                    protocol::items::InjectedContextKind::InitializationTools,
                    Vec::new(),
                ),
            ],
        );
        let head_items = vec![RolloutItem::Compacted(CompactedItem {
            message: "summary".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })];
        write_rollout_segment(&head, &head_items);
        write_segment_manifest(&head, &[&base, &middle, &head]);

        let recovered = recover_cold_read_compaction_fact(&head_items, &head, thread_id)
            .await
            .expect("recover lineage initialization")
            .expect("nearest initialization");
        let mut thread = thread_with_turns(build_display_turns_from_rollout_items(&head_items));
        restore_cold_read_compaction_fact(&mut thread, &recovered);
        let initialization_ids = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id,
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    ..
                } => Some(id.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(initialization_ids, vec!["init-nearest"]);
    }

    #[tokio::test]
    async fn cold_read_compaction_recovery_ignores_foreign_typed_boundaries() {
        let requested_thread_id = ThreadId::new();
        let foreign_thread_id = ThreadId::new();
        let temp = tempfile::tempdir().expect("tempdir");
        let base = temp.path().join("rollout.jsonl");
        let middle = temp.path().join("rollout.compact-000001.jsonl");
        let head = temp.path().join("rollout.compact-000002.jsonl");
        write_rollout_segment(
            &base,
            &[completed_context_for_thread(
                requested_thread_id,
                "requested-context",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            )],
        );
        write_rollout_segment(
            &middle,
            &[completed_context_for_thread(
                foreign_thread_id,
                "foreign-context",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            )],
        );
        let head_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_context_for_thread(
                foreign_thread_id,
                "foreign-head-context",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];
        write_rollout_segment(&head, &head_items);
        write_segment_manifest(&head, &[&base, &middle, &head]);

        let recovered = recover_cold_read_compaction_fact(&head_items, &head, requested_thread_id)
            .await
            .expect("recover requested lineage context")
            .expect("requested context");

        assert!(matches!(
            recovered,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id,
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem { id, .. }
                ),
                ..
            })) if thread_id == requested_thread_id && id == "requested-context"
        ));
    }

    #[tokio::test]
    async fn cold_read_compaction_recovery_does_not_treat_head_tools_as_boundary() {
        let thread_id = ThreadId::new();
        let temp = tempfile::tempdir().expect("tempdir");
        let base = temp.path().join("rollout.jsonl");
        let head = temp.path().join("rollout.compact-000001.jsonl");
        write_rollout_segment(
            &base,
            &[completed_context_for_thread(
                thread_id,
                "lineage-boundary",
                protocol::items::InjectedContextKind::Initialization,
                Vec::new(),
            )],
        );
        let tool_section = protocol::items::InjectedContextSection {
            id: Some("lineage-boundary:tools:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "[{\"name\":\"exec\"}]".to_string(),
            structured: None,
        };
        let head_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_context_for_thread(
                thread_id,
                "lineage-boundary:tools",
                protocol::items::InjectedContextKind::InitializationTools,
                vec![tool_section.clone()],
            ),
        ];
        write_rollout_segment(&head, &head_items);
        write_segment_manifest(&head, &[&base, &head]);

        let recovered = recover_cold_read_compaction_fact(&head_items, &head, thread_id)
            .await
            .expect("recover lineage boundary")
            .expect("boundary must not be shadowed by head tools");

        assert!(matches!(
            &recovered,
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem { id, .. }
                ),
                ..
            })) if id == "lineage-boundary"
        ));

        let mut thread = thread_with_turns(Vec::new());
        thread.id = thread_id.to_string();
        populate_thread_turns_for_persisted_read(&mut thread, &head_items);
        restore_cold_read_compaction_fact(&mut thread, &recovered);
        let items = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .collect::<Vec<_>>();
        assert!(matches!(
            items.as_slice(),
            [
                ThreadItem::ContextCompaction { .. },
                ThreadItem::AgentMessage { .. },
                ThreadItem::InjectedContext {
                    id,
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    sections,
                    ..
                },
            ] if id == "lineage-boundary"
                && sections.len() == 1
                && sections[0].id == tool_section.id
                && sections[0].text == tool_section.text
        ));
    }

    #[tokio::test]
    async fn cold_read_does_not_duplicate_compaction_already_in_head() {
        let thread_id = ThreadId::new();
        let temp = tempfile::tempdir().expect("tempdir");
        let missing_base = temp.path().join("missing-base.jsonl");
        let head = temp.path().join("rollout.compact-000001.jsonl");
        let head_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_context_for_thread(
                thread_id,
                "init-head",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];
        write_rollout_segment(&head, &head_items);
        write_segment_manifest(&head, &[&missing_base, &head]);

        assert!(
            recover_cold_read_compaction_fact(&head_items, &head, thread_id)
                .await
                .expect("head initialization avoids lineage injection")
                .is_none()
        );
        let turns = build_display_turns_from_rollout_items(&head_items);
        assert_eq!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| matches!(
                    item,
                    ThreadItem::InjectedContext {
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        ..
                    }
                ))
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn cold_read_compaction_recovery_fails_closed_on_incomplete_lineage() {
        let thread_id = ThreadId::new();
        let temp = tempfile::tempdir().expect("tempdir");
        let missing_base = temp.path().join("missing-base.jsonl");
        let head = temp.path().join("rollout.compact-000001.jsonl");
        let head_items = vec![RolloutItem::Compacted(CompactedItem {
            message: "summary".to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })];
        write_rollout_segment(&head, &head_items);
        write_segment_manifest(&head, &[&missing_base, &head]);

        let error = recover_cold_read_compaction_fact(&head_items, &head, thread_id)
            .await
            .expect_err("incomplete lineage must fail closed");
        assert!(
            error.to_string().contains("missing-base.jsonl"),
            "unexpected error: {error}"
        );
    }

    #[test]
    fn projection_keeps_latest_same_id_legacy_compaction_context() {
        let initial = completed_context(
            "init-1",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        let tool_section = protocol::items::InjectedContextSection {
            id: Some("init-1:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "exact tools".to_string(),
            structured: None,
        };
        let mut upgraded = completed_context(
            "init-1",
            protocol::items::InjectedContextKind::Initialization,
            vec![tool_section],
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut upgraded {
            event.turn_id = "turn-first-user".to_string();
        }
        let user = RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "hello".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        ));
        let marker = RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-compact".to_string(),
            item: protocol::items::TurnItem::ContextCompaction(
                protocol::items::ContextCompactionItem {
                    id: "compact-1".to_string(),
                    summary: Some("summary".to_string()),
                    replacement_history: Vec::new(),
                },
            ),
            completed_at_ms: 2,
        }));

        let turns = build_display_turns_from_rollout_items(&[
            marker,
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            initial,
            user,
            upgraded,
        ]);
        let items = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .collect::<Vec<_>>();
        let initialization_items = items
            .iter()
            .filter_map(|item| match item {
                ThreadItem::InjectedContext { id, sections, .. } if id == "init-1" => {
                    Some(sections)
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(initialization_items.len(), 1);
        assert_eq!(initialization_items[0][0].text, "exact tools");
        assert!(turns.iter().any(|turn| {
            turn.id == "turn-compact"
                && turn.items.iter().any(
                    |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == "init-1"),
                )
        }));
    }

    #[test]
    fn projection_keeps_compact_initialization_after_matching_completed_marker() {
        let mut ordinary_initialization = completed_context(
            "init-a",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut ordinary_initialization
        {
            event.turn_id = "turn-initialization".to_string();
            if let protocol::items::TurnItem::InjectedContext(context) = &mut event.item {
                context.injection_reason = Some("initialization".to_string());
            }
        }
        let compact_initialization = completed_context(
            "init-b",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        let rollout_items = vec![
            ordinary_initialization,
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            compact_initialization,
        ];
        let borrowed_turns = build_display_turns_from_rollout_items(&rollout_items);
        let owned_turns = build_display_turns_from_owned_rollout_items(rollout_items.clone());
        assert_eq!(
            owned_turns, borrowed_turns,
            "owned and borrowed projections must agree on compact initialization placement"
        );
        let mut thread = thread_with_turns(Vec::new());

        populate_projected_display_turns_from_rollout_items(&mut thread, &rollout_items);

        let active_items = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .collect::<Vec<_>>();
        assert!(
            matches!(active_items.as_slice(), [
                ThreadItem::ContextCompaction { id: compact_id, .. },
                ThreadItem::AgentMessage { id: summary_id, .. },
                ThreadItem::InjectedContext { id: initialization_id, .. },
            ] if summary_id == &format!("{compact_id}:summary")
                && initialization_id == "init-b"),
            "active compact segment must be marker, summary, then its initialization; normalized={borrowed_turns:?}; final={:?}",
            thread.turns
        );
    }

    #[test]
    fn projection_places_each_initialization_across_two_same_turn_compacts() {
        let mut turns = vec![turn(
            "turn-compact",
            vec![
                compact_initialization_item("init-b1"),
                context_compaction_item("compact-1"),
                agent_message_item("compact-1:summary", "summary one"),
                agent_message_item("suffix-1", "continued one"),
                compact_initialization_item("init-b2"),
                context_compaction_item("compact-2"),
                agent_message_item("compact-2:summary", "summary two"),
                agent_message_item("suffix-2", "continued two"),
            ],
        )];

        place_compaction_initialization_after_summary(&mut turns);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec![
                "compact-1",
                "compact-1:summary",
                "init-b1",
                "suffix-1",
                "compact-2",
                "compact-2:summary",
                "init-b2",
                "suffix-2",
            ]
        );
    }

    #[test]
    fn projection_rebuilds_strict_compaction_triples_and_keeps_latest_context_once() {
        let mut turns = vec![turn(
            "turn-compact",
            vec![
                context_compaction_item("compact-1"),
                agent_message_item("interleaved", "ordinary"),
                agent_message_item("compact-1:summary", "summary"),
                compact_initialization_item("context-old"),
                compact_initialization_item("context-latest"),
            ],
        )];

        place_compaction_initialization_after_summary(&mut turns);

        assert_eq!(
            turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec![
                "compact-1",
                "compact-1:summary",
                "context-latest",
                "interleaved",
            ]
        );
    }

    #[test]
    fn projection_merges_deterministic_compaction_tools_into_real_boundary() {
        let tool_section = protocol::items::InjectedContextSection {
            id: Some("boundary-1:tools:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "[{\"name\":\"exec\"}]".to_string(),
            structured: None,
        };
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            completed_context(
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_context(
                "boundary-1:tools",
                protocol::items::InjectedContextKind::CompactionTools,
                vec![tool_section.clone()],
            ),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let contexts = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id, kind, sections, ..
                } => Some((id, kind, sections)),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(contexts.len(), 1);
        assert_eq!(contexts[0].0, "boundary-1");
        assert_eq!(
            contexts[0].1,
            &Some(protocol::items::InjectedContextKind::CompactionBoundary)
        );
        assert_eq!(contexts[0].2.len(), 1);
        assert_eq!(contexts[0].2[0].id, tool_section.id);
        assert_eq!(contexts[0].2[0].kind, tool_section.kind);
        assert_eq!(contexts[0].2[0].text, tool_section.text);

        let flattened = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .collect::<Vec<_>>();
        let marker_index = flattened
            .iter()
            .position(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
            .expect("compaction marker");
        let summary_index = flattened
            .iter()
            .position(
                |item| matches!(item, ThreadItem::AgentMessage { text, .. } if text == "summary"),
            )
            .expect("compaction summary");
        let boundary_index = flattened
            .iter()
            .position(|item| {
                matches!(
                    item,
                    ThreadItem::InjectedContext {
                        id,
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        ..
                    } if id == "boundary-1"
                )
            })
            .expect("compaction boundary");
        assert!(marker_index < summary_index);
        assert!(summary_index < boundary_index);
    }

    #[test]
    fn projection_preserves_malformed_associated_compaction_tools_for_audit() {
        let malformed_section = protocol::items::InjectedContextSection {
            id: Some("wrong-section-id".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "malformed".to_string(),
            structured: None,
        };
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            completed_context(
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_context(
                "boundary-1:tools",
                protocol::items::InjectedContextKind::CompactionTools,
                vec![malformed_section],
            ),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let contexts = turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id, kind, sections, ..
                } => Some((id.as_str(), kind.clone(), sections)),
                _ => None,
            })
            .collect::<Vec<_>>();

        assert_eq!(contexts.len(), 2);
        assert!(contexts.iter().any(|(id, kind, sections)| {
            *id == "boundary-1"
                && *kind == Some(protocol::items::InjectedContextKind::CompactionBoundary)
                && sections.is_empty()
        }));
        assert!(contexts.iter().any(|(id, kind, _)| {
            *id == "boundary-1:tools"
                && *kind == Some(protocol::items::InjectedContextKind::CompactionTools)
        }));

        let mut thread = thread_with_turns(Vec::new());
        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);
        let restored_context_ids = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect::<HashSet<_>>();
        assert_eq!(
            restored_context_ids,
            HashSet::from(["boundary-1", "boundary-1:tools"])
        );
    }

    #[test]
    fn projection_hides_boundary_without_matching_compaction_triple() {
        let embedded_section = protocol::items::InjectedContextSection {
            id: Some("boundary-1:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "embedded".to_string(),
            structured: None,
        };
        let conflicting_child = protocol::items::InjectedContextSection {
            id: Some("wrong-section-id".to_string()),
            text: "child".to_string(),
            ..embedded_section.clone()
        };
        let rollout_items = vec![
            completed_context(
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                vec![embedded_section],
            ),
            completed_context(
                "boundary-1:tools",
                protocol::items::InjectedContextKind::CompactionTools,
                vec![conflicting_child],
            ),
        ];

        let mut turns = build_display_turns_from_rollout_items(&rollout_items);
        prune_turns_to_latest_compaction_boundary(&mut turns);
        place_compaction_initialization_after_summary(&mut turns);
        assert!(
            turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter_map(|item| match item {
                    ThreadItem::InjectedContext {
                        id, kind, sections, ..
                    } => Some((id, kind, sections)),
                    _ => None,
                })
                .next()
                .is_none()
        );
    }

    #[test]
    fn loaded_restore_merges_deterministic_compaction_tools_into_boundary() {
        let thread_id = ThreadId::new();
        let tool_section = protocol::items::InjectedContextSection {
            id: Some("boundary-1:tools:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "restored".to_string(),
            structured: None,
        };
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_context_for_thread(
                thread_id,
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_context_for_thread(
                thread_id,
                "boundary-1:tools",
                protocol::items::InjectedContextKind::CompactionTools,
                vec![tool_section],
            ),
        ];
        let mut thread = thread_with_turns(Vec::new());
        thread.id = thread_id.to_string();

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        let contexts = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id, kind, sections, ..
                } => Some((id, kind, sections)),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(contexts.len(), 1);
        assert_eq!(contexts[0].0, "boundary-1");
        assert_eq!(contexts[0].2[0].text, "restored");
        let items = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .collect::<Vec<_>>();
        assert!(matches!(
            items.as_slice(),
            [
                ThreadItem::ContextCompaction { .. },
                ThreadItem::AgentMessage { .. },
                ThreadItem::InjectedContext { id, .. },
            ] if id == "boundary-1"
        ));
    }

    #[test]
    fn projection_preserves_legacy_standalone_compaction_tools_without_boundary() {
        let rollout_items = vec![completed_context(
            "legacy-tools",
            protocol::items::InjectedContextKind::CompactionTools,
            Vec::new(),
        )];

        let turns = build_display_turns_from_rollout_items(&rollout_items);

        assert!(
            turns
                .iter()
                .flat_map(|turn| &turn.items)
                .any(|item| matches!(
                    item,
                    ThreadItem::InjectedContext {
                        id,
                        kind: Some(protocol::items::InjectedContextKind::CompactionTools),
                        ..
                    } if id == "legacy-tools"
                ))
        );
    }

    fn compaction_pair(id: &str, summary: &str) -> Vec<ThreadItem> {
        vec![
            context_compaction_item(id),
            agent_message_item(&format!("{id}:summary"), summary),
        ]
    }

    #[test]
    fn live_display_projection_ignores_provisional_compaction_started_marker() {
        let thread_id = ThreadId::new();
        let rollout_items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-compact".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id,
                turn_id: "turn-compact".to_string(),
                item: protocol::items::TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                    id: "old-agent".to_string(),
                    content: vec![protocol::items::AgentMessageContent::Text {
                        text: "old answer".to_string(),
                    }],
                    phase: None,
                    memory_citation: None,
                }),
                completed_at_ms: 2,
            })),
            RolloutItem::EventMsg(EventMsg::ItemStarted(ItemStartedEvent {
                thread_id,
                turn_id: "turn-compact".to_string(),
                item: protocol::items::TurnItem::ContextCompaction(
                    protocol::items::ContextCompactionItem {
                        id: "compact-provisional".to_string(),
                        summary: None,
                        replacement_history: Vec::new(),
                    },
                ),
                started_at_ms: 3,
            })),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let owned_turns = build_display_turns_from_owned_rollout_items(rollout_items);

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![ThreadItem::AgentMessage {
                id: "old-agent".to_string(),
                text: "old answer".to_string(),
                phase: None,
                memory_citation: None,
                created_at_ms: Some(2),
            }]
        );
        assert!(
            turns[0]
                .items
                .iter()
                .all(|item| !matches!(item, ThreadItem::ContextCompaction { .. }))
        );
    }

    #[test]
    fn flat_compaction_display_items_pairs_non_adjacent_summaries_by_typed_id() {
        let turn = turn(
            "compact-turn",
            vec![
                context_compaction_item("compact-1"),
                agent_message_item("ordinary", "ordinary output"),
                agent_message_item("compact-1:summary", "summary"),
            ],
        );

        assert_eq!(
            flat_compaction_display_items_for_turn(&turn),
            compaction_pair("compact-1", "summary")
        );
    }

    fn subscription_item(id: &str, subscription_id: &str, label: &str) -> ThreadItem {
        ThreadItem::BuiltinToolCall {
            started_at_ms: None,
            completed_at_ms: None,
            id: id.to_string(),
            tool: "event_command_subscribe".to_string(),
            arguments: serde_json::json!({
                "schedule": {
                    "kind": "every_interval",
                    "interval_ms": 60000,
                },
                "label": label,
            }),
            status: DynamicToolCallStatus::Completed,
            output: Some(serde_json::json!({
                "subscription_id": subscription_id,
            })),
        }
    }

    fn subscription_removal_item(id: &str, subscription_id: &str) -> ThreadItem {
        ThreadItem::BuiltinToolCall {
            started_at_ms: None,
            completed_at_ms: None,
            id: id.to_string(),
            tool: "event_command_unsubscribe".to_string(),
            arguments: serde_json::json!({
                "subscription_id": subscription_id,
            }),
            status: DynamicToolCallStatus::Completed,
            output: Some(serde_json::json!({
                "subscription_id": subscription_id,
                "unsubscribed": true,
            })),
        }
    }

    fn command_execution_item(id: &str, status: CommandExecutionStatus) -> ThreadItem {
        ThreadItem::CommandExecution {
            id: id.to_string(),
            command: "cargo test".to_string(),
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            process_id: Some("process-1".to_string()),
            source: app_server_protocol::CommandExecutionSource::Agent,
            status,
            notify_on: Some(app_server_protocol::CommandExecutionNotifyOn::Exit),
            command_actions: vec![app_server_protocol::CommandAction::Unknown {
                command: "cargo test".to_string(),
            }],
            aggregated_output: None,
            exit_code: None,
            duration_ms: None,
            // Matches `command_execution_rollout_item`'s begin started_at_ms so
            // projected live/rollout command items compare equal.
            created_at_ms: Some(1_000),
        }
    }

    fn command_execution_exit_notification_item(
        id: &str,
        command_item_id: &str,
        exit_code: i32,
    ) -> ThreadItem {
        ThreadItem::CommandExecutionNotification {
            id: id.to_string(),
            command_item_id: command_item_id.to_string(),
            kind: CommandExecutionNotificationKind::Exit,
            message: format!("Command {command_item_id} exited."),
            output: Some(format!("exit {exit_code}\n")),
            exit_code: Some(exit_code),
            created_at_ms: 3_000,
        }
    }

    fn command_execution_rollout_item(id: &str, turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ExecCommandBegin(
            protocol::protocol::ExecCommandBeginEvent {
                call_id: id.to_string(),
                started_at_ms: 1_000,
                process_id: Some("process-1".to_string()),
                turn_id: turn_id.to_string(),
                command: vec!["cargo".to_string(), "test".to_string()],
                cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
                parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                    cmd: "cargo test".to_string(),
                }],
                source: protocol::protocol::ExecCommandSource::Agent,
                interaction_input: None,
                notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
            },
        ))
    }

    fn command_exit_notification_rollout_item(
        id: &str,
        command_item_id: &str,
        turn_id: &str,
    ) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::CommandExecutionNotificationCompleted(
            protocol::protocol::CommandExecutionNotificationDisplayEvent {
                thread_id: ThreadId::new(),
                turn_id: turn_id.to_string(),
                id: id.to_string(),
                command_item_id: command_item_id.to_string(),
                kind: protocol::models::CommandExecutionNotificationKind::Exit,
                message: format!("Command {command_item_id} exited."),
                output: Some("done\n".to_string()),
                exit_code: Some(0),
                created_at_ms: 3_000,
                completed_at_ms: 3_001,
            },
        ))
    }

    fn agent_message_rollout_item(id: &str, turn_id: &str, text: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: turn_id.to_string(),
            item: protocol::items::TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                id: id.to_string(),
                content: vec![protocol::items::AgentMessageContent::Text {
                    text: text.to_string(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 3_002,
        }))
    }

    fn apply_rollout_command_projection(thread: &mut Thread, rollout_items: &[RolloutItem]) {
        thread.active_command_items = None;
        populate_projected_display_turns_from_rollout_items(thread, rollout_items);
        apply_active_command_items_from_projected_thread(thread);
    }

    fn turn(id: &str, items: Vec<ThreadItem>) -> Turn {
        Turn {
            id: id.to_string(),
            items: items.into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: Some(1),
            completed_at: Some(2),
            duration_ms: Some(100),
        }
    }

    #[test]
    fn restore_persisted_injected_context_turns_replaces_live_sections_with_persisted_item() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![injected_context_item("ctx-1", "live init context")],
        )]);
        let persisted_turns = vec![turn(
            "turn-1",
            vec![injected_context_item(
                "ctx-1",
                "persisted instruction_files text",
            )],
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(
            thread.turns[0].items,
            vec![injected_context_item(
                "ctx-1",
                "persisted instruction_files text"
            )]
        );
    }

    #[test]
    fn cold_restore_drops_pre_compaction_initialization_tools() {
        let payload = r#"[{"type":"custom","name":"shell"}]"#;
        let rollout_items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "initialization".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: ThreadId::new(),
                turn_id: "initialization".to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: "tools-1".to_string(),
                        kind: Some(protocol::items::InjectedContextKind::InitializationTools),
                        injection_reason: None,
                        title: "Initialization Tools".to_string(),
                        preview: "tool specifications captured at initialization".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "tools".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "Tools".to_string(),
                            text: payload.to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            })),
            RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "initialization".to_string(),
                last_agent_message: None,
                completed_at: Some(1),
                duration_ms: Some(0),
                time_to_first_token_ms: None,
            })),
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];
        let mut thread = thread_with_turns(Vec::new());

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        assert_eq!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| item.id() == "tools-1")
                .count(),
            0
        );
    }

    #[test]
    fn restore_persisted_injected_context_turns_inserts_missing_turn_without_dup_agent_items() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-2",
            vec![agent_message_item("msg-1", "final assistant output")],
        )]);
        let persisted_turns = vec![
            turn(
                "turn-1",
                vec![injected_context_item(
                    "ctx-1",
                    "persisted instruction_files text",
                )],
            ),
            turn(
                "turn-2",
                vec![
                    injected_context_item("ctx-2", "persisted compact init context"),
                    agent_message_item("msg-1", "older assistant output"),
                ],
            ),
        ];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 2);
        assert_eq!(
            thread.turns[0].items,
            vec![injected_context_item(
                "ctx-1",
                "persisted instruction_files text"
            )]
        );
        assert_eq!(
            thread.turns[1].items,
            vec![
                injected_context_item("ctx-2", "persisted compact init context"),
                agent_message_item("msg-1", "final assistant output"),
            ]
        );
    }

    #[test]
    fn restore_persisted_display_turns_from_rollout_items_synthesizes_marker_summary() {
        let mut thread = thread_with_turns(Vec::new());
        let thread_id = ThreadId::new();
        thread.id = thread_id.to_string();
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "compact summary body".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id,
                turn_id: "compact-turn".to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: "ctx-1".to_string(),
                        kind: Some(protocol::items::InjectedContextKind::Initialization),
                        injection_reason: Some("compaction".to_string()),
                        title: "Init Context".to_string(),
                        preview: "Init Context".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "User Preferences".to_string(),
                            text: "# User Preferences\n\nProject body".to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            })),
        ];

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        assert_eq!(thread.turns.len(), 1);
        assert!(matches!(
            thread.turns[0].items.as_slice(),
            [
                ThreadItem::ContextCompaction { id: marker_id, .. },
                ThreadItem::AgentMessage { id: summary_id, text, .. },
                ThreadItem::InjectedContext {
                    id,
                    kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                    injection_reason: Some(reason),
                    sections,
                    ..
                },
            ] if marker_id == "item-1"
                && summary_id == "item-1:summary"
                && text == "compact summary body"
                && id == "ctx-1"
                && reason == "compaction"
                && sections.len() == 1
                && sections[0].label == "User Preferences"
                && sections[0].text == "# User Preferences\n\nProject body"
        ));
        let first_restore = thread.turns.clone();

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        assert_eq!(thread.turns, first_restore);
    }

    #[test]
    fn restore_persisted_display_turns_keeps_each_compaction_pair() {
        let mut thread = thread_with_turns(Vec::new());
        let injected_context = |turn_id: &str, id: &str, text: &str| {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: ThreadId::new(),
                turn_id: turn_id.to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: id.to_string(),
                        kind: None,
                        injection_reason: None,
                        title: "Init Context".to_string(),
                        preview: "Init Context".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "Project".to_string(),
                            text: text.to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            }))
        };
        let rollout_items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "old-compact-turn".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::Compacted(CompactedItem {
                message: "old summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            injected_context("old-compact-turn", "old-ctx", "old context"),
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "latest-compact-turn".to_string(),
                started_at: Some(2),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::Compacted(CompactedItem {
                message: "latest summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            injected_context("latest-compact-turn", "latest-ctx", "latest context"),
        ];

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        assert_eq!(thread.turns.len(), 2);
        assert_eq!(thread.turns[0].id, "old-compact-turn");
        assert!(matches!(
            thread.turns[0].items.as_slice(),
            [
                ThreadItem::ContextCompaction { summary: None, .. },
                ThreadItem::AgentMessage { text: summary, .. },
            ] if summary == "old summary"
        ));
        assert_eq!(thread.turns[1].id, "latest-compact-turn");
        assert!(matches!(
            thread.turns[1].items.as_slice(),
            [
                ThreadItem::ContextCompaction { summary: None, .. },
                ThreadItem::AgentMessage { text: summary, .. },
                ThreadItem::InjectedContext { id, .. },
            ] if summary == "latest summary" && id == "latest-ctx"
        ));
    }

    #[test]
    fn restore_persisted_display_turns_replaces_live_marker_context_with_durable_summary() {
        let mut thread = thread_with_turns(vec![turn(
            "compact-turn",
            vec![
                context_compaction_item("item-2"),
                injected_context_item_with_label(
                    "ctx-1",
                    "User Preferences",
                    "# User Preferences\n\nProject body",
                ),
            ],
        )]);
        let persisted_turns = vec![turn(
            "compact-turn",
            [
                compaction_pair("item-1", "compact summary body"),
                vec![injected_context_item_with_label(
                    "ctx-1",
                    "User Preferences",
                    "# User Preferences\n\nProject body",
                )],
            ]
            .concat(),
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);
        prune_turns_to_latest_compaction_boundary(&mut thread.turns);

        assert_eq!(
            thread.turns[0].items,
            [
                compaction_pair("item-1", "compact summary body"),
                vec![injected_context_item_with_label(
                    "ctx-1",
                    "User Preferences",
                    "# User Preferences\n\nProject body"
                ),],
            ]
            .concat()
        );
    }

    #[test]
    fn restore_persisted_display_turns_recovers_head_compact_summary_before_live_marker() {
        let turn_id = "01a0d249-650b-73f3-89ab-7074cb750ed9";
        let init_context_id = "28a0f05b-3b5b-4f72-9da1-5f3dff71a395";
        let mut thread = thread_with_turns(vec![turn(
            turn_id,
            vec![
                context_compaction_item("item-2"),
                injected_context_item_with_label(
                    init_context_id,
                    "Permissions",
                    "danger-full-access",
                ),
                agent_message_item("live-message-1", "post-compact live suffix"),
            ],
        )]);
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "compact summary body".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
                turn_id: Some(turn_id.to_string()),
                trace_id: None,
                cwd: std::path::PathBuf::from("/tmp"),
                current_date: None,
                timezone: None,
                approval_policy: protocol::protocol::AskForApproval::Never,
                sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
                permission_profile: None,
                network: None,
                file_system_sandbox_policy: None,
                model: "test-model".to_string(),
                personality: None,
                collaboration_mode: None,
                effort: None,
                summary: protocol::config_types::ReasoningSummary::Auto,
                user_instructions: None,
                developer_instructions: None,
                init_context_snapshot: None,
                final_output_json_schema: None,
                truncation_policy: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: ThreadId::new(),
                turn_id: turn_id.to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: init_context_id.to_string(),
                        kind: None,
                        injection_reason: None,
                        title: "Init Context".to_string(),
                        preview: "Permissions • Apps • Skills".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "Permissions".to_string(),
                            text: "danger-full-access".to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            })),
        ];

        for id in [None, Some(String::new()), Some(turn_id.to_string())] {
            let mut original = rollout_items.clone();
            let RolloutItem::TurnContext(context) = &mut original[1] else {
                panic!("expected context after compact summary");
            };
            context.turn_id = id;
            context.developer_instructions = Some("model-only context".repeat(128));
            let compact = compact_native_turn_resume_display_input(&original);
            let mut expected = thread.clone();
            let mut actual = thread.clone();
            restore_persisted_display_turns_from_rollout_items(&mut expected, &original);
            restore_persisted_display_turns_from_rollout_items(&mut actual, &compact);
            assert_eq!(actual, expected);
        }

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);
        prune_turns_to_latest_compaction_boundary(&mut thread.turns);

        assert_eq!(
            thread.turns[0]
                .items
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec![
                "item-1",
                "item-1:summary",
                init_context_id,
                "live-message-1"
            ]
        );
        assert!(matches!(
            &thread.turns[0].items[1],
            ThreadItem::AgentMessage { text, .. } if text == "compact summary body"
        ));
    }

    #[test]
    fn build_display_turns_from_rollout_items_recovers_compact_summary_response_prefix() {
        let rollout_items = vec![
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "recovered compact summary".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context restored after compact".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: ThreadId::new(),
                turn_id: "compact-turn".to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: "ctx-1".to_string(),
                        kind: None,
                        injection_reason: None,
                        title: "Init Context".to_string(),
                        preview: "Init Context".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "User Preferences".to_string(),
                            text: "# User Preferences\n\nProject body".to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            })),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let owned_turns = build_display_turns_from_owned_rollout_items(rollout_items);

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            [
                compaction_pair("item-1", "recovered compact summary"),
                vec![injected_context_item_with_label(
                    "ctx-1",
                    "User Preferences",
                    "# User Preferences\n\nProject body"
                ),],
            ]
            .concat()
        );
    }

    #[test]
    fn build_display_turns_from_rollout_items_does_not_recover_inter_agent_envelope_as_compact_summary()
     {
        let rollout_items = vec![
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: concat!(
                        "Inter-agent communication received.\n",
                        "Author: /self/owner_dev_3\n",
                        "Recipient: /self\n",
                        "Operation: child_completion\n",
                        "Status: Completed(Some(\"done\"))\n",
                        "Lifecycle status: Final { result: Completed { last_agent_message: Some(\"done\") } }\n",
                        "Content:\n",
                        "done"
                    )
                    .to_string(),
                }],
                phase: None,
            }),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context restored after compact".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: ThreadId::new(),
                turn_id: "compact-turn".to_string(),
                item: protocol::items::TurnItem::InjectedContext(
                    protocol::items::InjectedContextItem {
                        id: "ctx-1".to_string(),
                        kind: None,
                        injection_reason: None,
                        title: "Init Context".to_string(),
                        preview: "Init Context".to_string(),
                        sections: vec![protocol::items::InjectedContextSection {
                            id: None,
                            kind: "other".to_string(),
                            channel: None,
                            placement: None,
                            order: None,
                            label: "User Preferences".to_string(),
                            text: "# User Preferences\n\nProject body".to_string(),
                            structured: None,
                        }],
                    },
                ),
                completed_at_ms: 1,
            })),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);

        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            vec![
                context_compaction_item("item-1"),
                injected_context_item_with_label(
                    "ctx-1",
                    "User Preferences",
                    "# User Preferences\n\nProject body"
                ),
            ]
        );
        assert!(
            !turns[0].items.iter().any(|item| matches!(
                item,
                ThreadItem::AgentMessage { text, .. }
                    if text.contains("Inter-agent communication received.")
            )),
            "raw inter-agent envelopes must not be projected as visible compact summaries"
        );
    }

    #[test]
    fn build_display_turns_from_rollout_items_does_not_display_generic_response_messages() {
        let rollout_items = vec![RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: "model context only".to_string(),
            }],
            phase: None,
        })];

        let turns = build_display_turns_from_rollout_items(&rollout_items);

        assert!(turns.is_empty());
    }

    #[test]
    fn build_display_turns_from_rollout_items_does_not_treat_plain_response_before_compact_as_summary()
     {
        let rollout_items = vec![
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "ordinary model context assistant output".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].items, vec![context_compaction_item("item-1")]);
    }

    #[test]
    fn build_display_turns_from_rollout_items_prefers_persisted_compacted_item() {
        let rollout_items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "persisted compacted summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![ContentItem::OutputText {
                    text: "fallback summary must not duplicate".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context restored after compact".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let owned_turns = build_display_turns_from_owned_rollout_items(rollout_items);

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.len(), 1);
        assert_eq!(
            turns[0].items,
            compaction_pair("item-1", "persisted compacted summary")
        );
    }

    #[test]
    fn build_display_turns_from_rollout_items_filters_extended_only_events() {
        let retained_payload = format!("visible-{}", "a".repeat(1024 * 1024));
        let rollout_items = vec![
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: Some(1),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::EventMsg(EventMsg::AgentMessage(
                protocol::protocol::AgentMessageEvent {
                    message: retained_payload.clone(),
                    phase: None,
                    memory_citation: None,
                },
            )),
            RolloutItem::EventMsg(EventMsg::Error(ErrorEvent {
                message: format!("filtered-{}", "b".repeat(1024 * 1024)),
                codex_error_info: None,
            })),
            RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
                turn_id: "turn-1".to_string(),
                last_agent_message: None,
                completed_at: Some(2),
                duration_ms: Some(1),
                time_to_first_token_ms: None,
            })),
        ];

        let turns = build_display_turns_from_rollout_items(&rollout_items);
        let owned_turns = build_display_turns_from_owned_rollout_items(rollout_items);

        assert_eq!(owned_turns, turns);
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].status, TurnStatus::Completed);
        assert_eq!(turns[0].error, None);
        assert_eq!(
            turns[0].items,
            vec![agent_message_item("item-1", &retained_payload)]
        );
    }

    #[test]
    fn projected_display_turns_keep_activity_sidecars_after_compact_pruning() {
        let subscription = subscription_item(
            "active-subscription:sub-schedule",
            "sub-schedule",
            "standup",
        );
        let command = command_execution_item("exec-1", CommandExecutionStatus::InProgress);
        let mut thread = thread_with_turns(Vec::new());
        let turns = vec![
            turn(
                "turn-old",
                vec![command_execution_item(
                    "exec-before-compact",
                    CommandExecutionStatus::InProgress,
                )],
            ),
            turn("turn-compact", vec![context_compaction_item("compact-1")]),
            turn("active-subscriptions", vec![subscription.clone()]),
            turn("active-commands", vec![command.clone()]),
        ];

        apply_projected_display_turns(&mut thread, turns);
        apply_active_command_items_from_projected_thread(&mut thread);

        assert_eq!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter().map(ThreadItem::id))
                .collect::<Vec<_>>(),
            vec!["compact-1"]
        );
        assert_eq!(thread.active_subscription_items, Some(vec![subscription]));
        assert_eq!(thread.active_command_items, Some(vec![command]));
    }

    #[test]
    fn persisted_read_extracts_activity_before_compaction_pruning() {
        let command_id = "exec-before-compact";
        let rollout_items = vec![
            agent_message_rollout_item("msg-before", "turn-before", "before"),
            command_execution_rollout_item(command_id, "active-commands"),
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-compact".to_string(),
                started_at: Some(2),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            RolloutItem::Compacted(CompactedItem {
                message: "compact summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
                turn_id: "turn-after".to_string(),
                started_at: Some(3),
                model_context_window: None,
                collaboration_mode_kind: Default::default(),
            })),
            agent_message_rollout_item("msg-after", "turn-after", "after"),
        ];
        let mut thread = thread_with_turns(Vec::new());

        populate_thread_turns_for_persisted_read(&mut thread, &rollout_items);

        assert_eq!(
            thread
                .turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["turn-compact", "turn-after"]
        );
        assert!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }))
        );
        assert!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .any(|item| item.id() == "msg-after")
        );
        assert_eq!(
            thread
                .active_command_items
                .as_ref()
                .expect("active command snapshot")
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec![command_id, command_id]
        );
    }

    #[test]
    fn projected_active_commands_keep_turn_then_sidecar_first_seen_order() {
        let turn_first =
            command_execution_item("exec-turn-first", CommandExecutionStatus::InProgress);
        let turn_second =
            command_execution_item("exec-turn-second", CommandExecutionStatus::InProgress);
        let sidecar_last =
            command_execution_item("exec-sidecar-last", CommandExecutionStatus::InProgress);
        let mut thread = thread_with_turns(vec![
            turn(
                "turn-1",
                vec![
                    turn_first.clone(),
                    command_execution_item("exec-completed", CommandExecutionStatus::Completed),
                ],
            ),
            turn("turn-2", vec![turn_second.clone()]),
        ]);
        thread.active_command_items = Some(vec![
            turn_first.clone(),
            sidecar_last.clone(),
            turn_second.clone(),
        ]);

        apply_active_command_items_from_projected_thread(&mut thread);

        assert_eq!(
            thread.active_command_items,
            Some(vec![turn_first, turn_second, sidecar_last])
        );
    }

    #[test]
    fn projected_live_display_turns_preserve_pre_compaction_initialization_tools() {
        let tools = initialization_tools_item("tools-live", "[]");
        let mut thread = thread_with_turns(Vec::new());
        let turns = vec![
            turn("initialization", vec![tools.clone()]),
            turn("turn-compact", vec![context_compaction_item("compact-1")]),
        ];

        apply_projected_display_turns(&mut thread, turns);

        assert_eq!(thread.turns[0].id, "initialization");
        assert_eq!(thread.turns[0].items, vec![tools]);
        assert_eq!(
            thread
                .turns
                .iter()
                .flat_map(|turn| turn.items.iter())
                .filter(|item| item.id() == "tools-live")
                .count(),
            1
        );
    }

    #[test]
    fn restore_persisted_display_turns_keeps_active_subscription_out_of_turns() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        let persisted_turns = vec![
            turn(
                "turn-1",
                vec![agent_message_item("msg-1", "thread restored live")],
            ),
            turn(
                "active-subscriptions",
                vec![subscription_item(
                    "active-subscription:sub-schedule",
                    "sub-schedule",
                    "standup",
                )],
            ),
        ];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert!(thread.active_subscription_items.is_none());
    }

    #[test]
    fn apply_runtime_activity_items_from_turns_sets_subscription_current_state_items() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        let persisted_turns = vec![
            turn(
                "turn-1",
                vec![agent_message_item("msg-1", "thread restored live")],
            ),
            turn(
                "active-subscriptions",
                vec![subscription_item(
                    "active-subscription:sub-schedule",
                    "sub-schedule",
                    "standup",
                )],
            ),
        ];

        apply_runtime_activity_items_from_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(
            thread.active_subscription_items,
            Some(vec![subscription_item(
                "active-subscription:sub-schedule",
                "sub-schedule",
                "standup"
            )])
        );
    }

    #[test]
    fn active_subscription_snapshot_projects_no_schedule_items() {
        // Schedule moved to the client-owned MCP server, so the backend no
        // longer projects `active_subscription_items` from persisted state.
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "sub-command".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: Some("logs".to_string()),
        }];

        let items = active_subscription_items_from_rollout_items(&subscriptions, &[]);

        assert!(items.is_empty());
    }

    #[test]
    fn apply_runtime_activity_items_from_turns_sets_command_current_state_items() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        let persisted_turns = vec![
            turn(
                "turn-1",
                vec![agent_message_item("msg-1", "thread restored live")],
            ),
            turn(
                "active-commands",
                vec![command_execution_item(
                    "exec-1",
                    CommandExecutionStatus::InProgress,
                )],
            ),
        ];

        apply_runtime_activity_items_from_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(
            thread.active_command_items,
            Some(vec![command_execution_item(
                "exec-1",
                CommandExecutionStatus::InProgress
            )])
        );
    }

    #[test]
    fn restore_persisted_display_turns_from_rollout_items_ignores_session_meta_display_snapshot() {
        use protocol::protocol::RolloutItem;
        use protocol::protocol::SessionMeta;
        use protocol::protocol::SessionMetaLine;
        use protocol::subscriptions::PersistedSubscription;

        let mut thread = thread_with_turns(Vec::new());
        let rollout_items = vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                subscriptions: Some(vec![PersistedSubscription::EventCommand {
                    subscription_id: "sub-command".to_string(),
                    command: "tail -f log".to_string(),
                    cwd: None,
                    label: Some("logs".to_string()),
                }]),
                ..SessionMeta::default()
            },
            git: None,
        })];

        restore_persisted_display_turns_from_rollout_items(&mut thread, &rollout_items);

        assert!(thread.turns.is_empty());
        assert!(thread.active_subscription_items.is_none());
    }

    #[test]
    fn restore_persisted_display_turns_skips_duplicate_schedule_subscription() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![subscription_item(
                "call-schedule",
                "sub-schedule",
                "standup",
            )],
        )]);
        let persisted_turns = vec![turn(
            "active-subscriptions",
            vec![subscription_item(
                "active-subscription:sub-schedule",
                "sub-schedule",
                "standup",
            )],
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert!(thread.active_subscription_items.is_none());
        assert_eq!(
            thread.turns[0].items,
            vec![subscription_item(
                "call-schedule",
                "sub-schedule",
                "standup"
            )]
        );
    }

    #[test]
    fn restore_persisted_display_turns_inserts_empty_snapshot_cleanup_turn() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        let persisted_turns = vec![turn(
            "active-subscriptions",
            vec![subscription_removal_item(
                "active-subscription:sub-schedule:inactive",
                "sub-schedule",
            )],
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert!(thread.active_subscription_items.is_none());
        apply_runtime_activity_items_from_turns(&mut thread, &persisted_turns);
        assert_eq!(
            thread.active_subscription_items,
            Some(vec![subscription_removal_item(
                "active-subscription:sub-schedule:inactive",
                "sub-schedule"
            )])
        );
    }

    #[test]
    fn apply_runtime_activity_items_from_turns_clears_current_state_with_empty_turns() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        thread.active_subscription_items = Some(vec![subscription_item(
            "active-subscription:sub-schedule",
            "sub-schedule",
            "standup",
        )]);
        thread.active_command_items = Some(vec![command_execution_item(
            "exec-1",
            CommandExecutionStatus::InProgress,
        )]);
        let persisted_turns = vec![
            turn("active-subscriptions", Vec::new()),
            turn("active-commands", Vec::new()),
        ];

        apply_runtime_activity_items_from_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.active_subscription_items, Some(Vec::new()));
        assert_eq!(thread.active_command_items, Some(Vec::new()));
        assert_eq!(thread.turns.len(), 1);
    }

    #[test]
    fn projected_activity_partition_matches_borrowed_semantics() {
        let projected_turns = vec![
            turn(
                "turn-success",
                vec![command_execution_item(
                    "exec-success",
                    CommandExecutionStatus::InProgress,
                )],
            ),
            turn(
                "active-subscriptions",
                vec![subscription_item(
                    "active-subscription:sub-one",
                    "sub-one",
                    "first",
                )],
            ),
            turn(
                "active-commands",
                vec![
                    command_execution_item("exec-success", CommandExecutionStatus::InProgress),
                    command_execution_item("exec-running-one", CommandExecutionStatus::InProgress),
                ],
            ),
            turn(
                "turn-failure",
                vec![
                    command_execution_item("exec-failure", CommandExecutionStatus::InProgress),
                    command_execution_exit_notification_item(
                        "exec-success:notification:exit",
                        "exec-success",
                        0,
                    ),
                    command_execution_exit_notification_item(
                        "exec-failure:notification:exit",
                        "exec-failure",
                        7,
                    ),
                ],
            ),
            turn(
                "active-subscriptions",
                vec![subscription_item(
                    "active-subscription:sub-two",
                    "sub-two",
                    "second",
                )],
            ),
            turn(
                "active-commands",
                vec![command_execution_item(
                    "exec-running-two",
                    CommandExecutionStatus::InProgress,
                )],
            ),
            turn(
                "turn-final",
                vec![agent_message_item("msg-final", "finished")],
            ),
        ];
        let mut borrowed = thread_with_turns(projected_turns.clone());
        let borrowed_source = borrowed.turns.clone();
        apply_runtime_activity_items_from_turns(&mut borrowed, &borrowed_source);
        let mut owned = thread_with_turns(projected_turns);

        apply_runtime_activity_items_from_projected_turns(&mut owned);

        assert_eq!(owned, borrowed);
        assert_eq!(
            owned
                .turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["turn-success", "turn-failure", "turn-final"]
        );
        assert_eq!(
            owned
                .active_subscription_items
                .as_ref()
                .expect("subscription snapshot")
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["active-subscription:sub-one", "active-subscription:sub-two"]
        );
        assert_eq!(
            owned
                .active_command_items
                .as_ref()
                .expect("command snapshot")
                .iter()
                .map(ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["exec-running-one", "exec-running-two"]
        );
        assert!(matches!(
            &owned.turns[0].items[0],
            ThreadItem::CommandExecution {
                status: CommandExecutionStatus::Completed,
                exit_code: Some(0),
                ..
            }
        ));
        assert!(matches!(
            &owned.turns[1].items[0],
            ThreadItem::CommandExecution {
                status: CommandExecutionStatus::Failed,
                exit_code: Some(7),
                ..
            }
        ));
    }

    #[test]
    fn projected_activity_partition_preserves_absent_and_present_empty_fields() {
        let stale_subscription = subscription_item("active-subscription:stale", "stale", "stale");
        let stale_command =
            command_execution_item("stale-exec", CommandExecutionStatus::InProgress);
        let mut absent = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "ordinary")],
        )]);
        absent.active_subscription_items = Some(vec![stale_subscription.clone()]);
        absent.active_command_items = Some(vec![stale_command.clone()]);

        apply_runtime_activity_items_from_projected_turns(&mut absent);

        assert_eq!(
            absent.active_subscription_items,
            Some(vec![stale_subscription])
        );
        assert_eq!(absent.active_command_items, Some(vec![stale_command]));

        let mut present_empty = thread_with_turns(vec![
            turn("active-subscriptions", Vec::new()),
            turn("turn-1", vec![agent_message_item("msg-1", "ordinary")]),
            turn("active-commands", Vec::new()),
        ]);
        present_empty.active_subscription_items = Some(vec![subscription_item(
            "active-subscription:stale",
            "stale",
            "stale",
        )]);
        present_empty.active_command_items = Some(vec![command_execution_item(
            "stale-exec",
            CommandExecutionStatus::InProgress,
        )]);

        apply_runtime_activity_items_from_projected_turns(&mut present_empty);

        assert_eq!(present_empty.active_subscription_items, Some(Vec::new()));
        assert_eq!(present_empty.active_command_items, Some(Vec::new()));
        assert_eq!(
            present_empty
                .turns
                .iter()
                .map(|turn| turn.id.as_str())
                .collect::<Vec<_>>(),
            vec!["turn-1"]
        );
    }

    #[test]
    fn projected_activity_partition_moves_large_ordinary_item_payload() {
        let text = "x".repeat(1024 * 1024);
        let text_ptr = text.as_ptr();
        let mut thread = thread_with_turns(vec![turn(
            "turn-large",
            vec![ThreadItem::AgentMessage {
                id: "msg-large".to_string(),
                text,
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            }],
        )]);

        apply_runtime_activity_items_from_projected_turns(&mut thread);

        let ThreadItem::AgentMessage { text, .. } = &thread.turns[0].items[0] else {
            panic!("expected agent message");
        };
        assert_eq!(text.as_ptr(), text_ptr);
        assert_eq!(text.len(), 1024 * 1024);
        assert!(text.bytes().all(|byte| byte == b'x'));
    }

    #[test]
    fn rollout_active_command_items_override_stale_current_state_items() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        thread.active_command_items = Some(vec![command_execution_item(
            "stale-exec",
            CommandExecutionStatus::InProgress,
        )]);
        let rollout_items = vec![command_execution_rollout_item("live-exec", "turn-live")];

        apply_rollout_command_projection(&mut thread, &rollout_items);

        assert_eq!(
            thread.active_command_items,
            Some(vec![command_execution_item(
                "live-exec",
                CommandExecutionStatus::InProgress
            )])
        );
    }

    #[test]
    fn restore_persisted_display_turns_preserves_live_command_items() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-live",
            vec![
                agent_message_item("msg-1", "thinking"),
                command_execution_item("exec-running", CommandExecutionStatus::InProgress),
            ],
        )]);
        let persisted_turns = vec![turn(
            "turn-live",
            vec![injected_context_item("ctx-1", "restored instructions")],
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert_eq!(
            thread.turns[0].items,
            vec![
                injected_context_item("ctx-1", "restored instructions"),
                agent_message_item("msg-1", "thinking"),
                command_execution_item("exec-running", CommandExecutionStatus::InProgress),
            ]
        );
    }

    #[test]
    fn rollout_active_command_items_use_only_in_progress_commands() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![agent_message_item("msg-1", "thread restored live")],
        )]);
        let rollout_items = vec![
            command_execution_rollout_item("exec-running", "turn-live"),
            command_execution_rollout_item("exec-done", "turn-live"),
            command_exit_notification_rollout_item(
                "exec-done:notification:exit",
                "exec-done",
                "turn-live",
            ),
        ];

        apply_rollout_command_projection(&mut thread, &rollout_items);

        assert_eq!(
            thread.active_command_items,
            Some(vec![command_execution_item(
                "exec-running",
                CommandExecutionStatus::InProgress
            )])
        );
    }

    #[test]
    fn command_exit_notification_completes_cross_turn_command_and_clears_stale_active_item() {
        let mut thread = thread_with_turns(Vec::new());
        thread.active_command_items = Some(vec![command_execution_item(
            "exec-running",
            CommandExecutionStatus::InProgress,
        )]);
        let rollout_items = vec![
            command_execution_rollout_item("exec-running", "turn-command"),
            command_exit_notification_rollout_item(
                "exec-running:notification:exit",
                "exec-running",
                "turn-exit",
            ),
            agent_message_rollout_item("msg-after", "turn-exit", "next output"),
        ];

        apply_rollout_command_projection(&mut thread, &rollout_items);

        assert_eq!(thread.active_command_items, Some(Vec::new()));
        let command_item = thread.turns[0]
            .items
            .iter()
            .find(|item| item.id() == "exec-running")
            .expect("command item should remain in its original turn");
        assert!(matches!(
            command_item,
            ThreadItem::CommandExecution {
                status: CommandExecutionStatus::Completed,
                aggregated_output: Some(output),
                exit_code: Some(0),
                ..
            } if output == "done\n"
        ));
        assert_eq!(
            thread.turns[1]
                .items
                .iter()
                .map(app_server_protocol::ThreadItem::id)
                .collect::<Vec<_>>(),
            vec!["exec-running:notification:exit", "msg-after"]
        );
    }

    /// Exit reconciliation is copy-on-write: only the turn holding the command
    /// that actually changes may be copied. A turn with no matching command
    /// must keep sharing the cached item buffer (and so must every turn when
    /// there is no exit notification at all).
    #[test]
    fn exit_reconciliation_copies_only_affected_turns() {
        let mut thread = thread_with_turns(vec![
            turn(
                "turn-command",
                vec![command_execution_item(
                    "exec-running",
                    CommandExecutionStatus::InProgress,
                )],
            ),
            turn(
                "turn-exit",
                vec![command_execution_exit_notification_item(
                    "exec-running:notification:exit",
                    "exec-running",
                    0,
                )],
            ),
            turn("turn-other", vec![agent_message_item("msg-1", "hello")]),
        ]);
        let shared = thread.clone();

        reconcile_command_execution_exit_notifications(&mut thread);

        assert!(
            !thread.turns[0].items.shares_storage(&shared.turns[0].items),
            "the turn whose command exit is reconciled must own its items"
        );
        assert!(
            thread.turns[1].items.shares_storage(&shared.turns[1].items),
            "the turn that only carries the notification must not be copied"
        );
        assert!(
            thread.turns[2].items.shares_storage(&shared.turns[2].items),
            "an unrelated turn must not be copied"
        );
        assert!(matches!(
            thread.turns[0].items[0],
            ThreadItem::CommandExecution {
                status: CommandExecutionStatus::Completed,
                ..
            }
        ));

        // With no exit notification, reconciliation is a pure read: nothing is
        // copied at all.
        let mut quiet = thread_with_turns(vec![
            turn(
                "turn-command",
                vec![command_execution_item(
                    "exec-running",
                    CommandExecutionStatus::InProgress,
                )],
            ),
            turn("turn-other", vec![agent_message_item("msg-1", "hello")]),
        ]);
        let quiet_shared = quiet.clone();
        reconcile_command_execution_exit_notifications(&mut quiet);
        for (turn, original) in quiet.turns.iter().zip(quiet_shared.turns.iter()) {
            assert!(
                turn.items.shares_storage(&original.items),
                "a no-op reconciliation must not copy any turn"
            );
        }
    }

    #[test]
    fn rollout_active_command_items_clear_stale_commands_when_snapshot_has_none() {
        let mut thread = thread_with_turns(Vec::new());
        thread.active_command_items = Some(vec![command_execution_item(
            "stale-exec",
            CommandExecutionStatus::InProgress,
        )]);

        apply_rollout_command_projection(&mut thread, &[]);

        assert_eq!(thread.active_command_items, Some(Vec::new()));
    }

    fn assert_shared_projection_matches_owned(items: &[RolloutItem], thread_id: ThreadId) -> bool {
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let requires_rewrite = display_projection_requires_owned_rewrite(&refs, Some(thread_id));
        let owned =
            build_display_turns_from_owned_rollout_items_for_thread(items.to_vec(), thread_id);
        let borrowed = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id));
        if requires_rewrite {
            // The probe and the borrowed builder run the same pipeline, so the
            // builder must refuse rather than emit a half-rewritten view.
            assert!(
                borrowed.is_none(),
                "probe demanded a fallback but the borrowed builder produced turns"
            );
        } else {
            let borrowed = borrowed.expect("borrowed fast path must produce turns");
            assert_eq!(
                borrowed, owned,
                "borrowed fast path diverged from owned projection"
            );
        }
        requires_rewrite
    }

    fn assistant_response(text: &str) -> RolloutItem {
        RolloutItem::ResponseItem(ResponseItem::Message {
            id: None,
            role: "assistant".to_string(),
            content: vec![ContentItem::OutputText {
                text: text.to_string(),
            }],
            phase: None,
        })
    }

    /// A large history: one `initialization -> compaction` rewrite followed by
    /// `turns` distinct user/agent turns (each on its own turn id so the
    /// projection does not collapse them).
    fn large_rewrite_history(thread_id: ThreadId, turns: usize) -> Vec<RolloutItem> {
        let mut items = Vec::new();
        items.push(completed_context_for_thread(
            thread_id,
            "init-rewrite",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        ));
        let with_turn = |mut item: RolloutItem, turn_id: &str| {
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.turn_id = turn_id.to_string();
            }
            item
        };
        for turn in 0..turns {
            let turn_id = format!("turn-{turn}");
            items.push(with_turn(
                completed_user_for_thread(
                    thread_id,
                    &format!("user-{turn}"),
                    &format!("hello {turn}"),
                ),
                &turn_id,
            ));
            items.push(with_turn(
                completed_agent_for_thread(
                    thread_id,
                    &format!("agent-{turn}"),
                    &format!("hi {turn}"),
                ),
                &turn_id,
            ));
        }
        items
    }

    /// Gate for the B follow-up: prove that projecting the *raw* resumed history
    /// via the borrowed path produces the same `PersistedDisplayProjection`
    /// (turns + compaction count) as the current A input
    /// (`compact_native_turn_resume_display_input` + owned prepare). If this
    /// diverges, dropping `compact_native` is unsafe.
    fn assert_owned_prepare_matches_compact_native_input(
        items: &[RolloutItem],
        thread_id: ThreadId,
    ) {
        // A path: compact_native (raw history) -> owned prepare.
        let compacted = compact_native_turn_resume_display_input(items);
        let owned = prepare_persisted_display_projection_owned(Some(thread_id), compacted);

        // B path: owned prepare on the raw history directly (the shape B would
        // feed after deleting compact_native; still owned so it exercises the
        // exact same prepare pipeline on the same item contents).
        let raw_owned = prepare_persisted_display_projection_owned(Some(thread_id), items.to_vec());

        assert_eq!(
            serde_json::to_value(&owned.persisted_turns).unwrap(),
            serde_json::to_value(&raw_owned.persisted_turns).unwrap(),
            "compact_native input must project to identical turns as raw history"
        );
        assert_eq!(
            owned.history_compaction_count, raw_owned.history_compaction_count,
            "compact_native input must yield the same compaction count"
        );
    }

    #[test]
    fn compact_native_input_matches_raw_history_projection() {
        let thread_id = ThreadId::new();

        // Plain history with a compaction boundary.
        let plain = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
            completed_context_for_thread(
                thread_id,
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];
        assert_owned_prepare_matches_compact_native_input(&plain, thread_id);

        // Initialization rewrite + many distinct turns.
        let large = large_rewrite_history(thread_id, 12);
        assert_owned_prepare_matches_compact_native_input(&large, thread_id);

        // TurnContext is the axis `compact_native` rewrites (it zeroes every
        // field except `turn_id`). Put one *inside* a turn it binds (turn_id ==
        // "turn-0") so its turn_id actually participates in turn binding. The
        // display projection reads only `turn_id` from a TurnContext (every
        // other field is irrelevant to it), so this makes the parity a real
        // falsifier: if compact_native altered the projected turn_id, the two
        // paths would diverge here.
        let mut with_turn_context = Vec::new();
        with_turn_context.push(completed_context_for_thread(
            thread_id,
            "init-rewrite",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        ));
        with_turn_context.push(RolloutItem::TurnContext(turn_context_fixture(
            "turn-0",
            "developer instructions ".repeat(2048),
        )));
        with_turn_context.push({
            let mut item = completed_user_for_thread(thread_id, "user-0", "hello 0");
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.turn_id = "turn-0".to_string();
            }
            item
        });
        with_turn_context.push({
            let mut item = completed_agent_for_thread(thread_id, "agent-0", "hi 0");
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.turn_id = "turn-0".to_string();
            }
            item
        });
        assert_owned_prepare_matches_compact_native_input(&with_turn_context, thread_id);
    }

    fn turn_context_fixture(
        turn_id: &str,
        developer_instructions: String,
    ) -> protocol::protocol::TurnContextItem {
        protocol::protocol::TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::OnRequest,
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: Some(developer_instructions),
            init_context_snapshot: None,
            final_output_json_schema: None,
            truncation_policy: None,
        }
    }

    /// Documents why the B follow-up cannot simply borrow the raw slice: the
    /// owned `prepare` computes boundary facts on the *rewritten* projection
    /// items (an `Initialization`+`compaction` context becomes
    /// `CompactionBoundary`). A borrowed prepare that scanned the *raw* slice
    /// would miss that rewritten boundary and diverge. This test pins the gap so
    /// any future borrowed prepare must carry the rewrite result, not rescan raw.
    #[test]
    fn boundary_facts_on_raw_slice_miss_rewritten_boundary() {
        let thread_id = ThreadId::new();
        let mut rewrite = completed_context_for_thread(
            thread_id,
            "init-rewrite",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut rewrite
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("compaction".to_string());
        }
        let items = vec![
            rewrite,
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
        ];

        let rewritten_items = compact_display_projection_rollout_items(&items, Some(thread_id));
        let raw_boundary = boundary_facts_from_rollout_items(&items);
        let rewritten_boundary = boundary_facts_from_rollout_items(&rewritten_items);
        // The owned path (rewritten items) sees the boundary; a naive raw scan
        // does not. This is exactly why deleting `compact_native` + borrowing the
        // raw slice is not byte-equivalent for histories with compaction-reason
        // initialization contexts.
        assert!(
            raw_boundary.is_empty(),
            "raw slice must not see the rewritten boundary (this is the B risk)"
        );
        assert_eq!(
            rewritten_boundary.len(),
            1,
            "the rewritten projection must surface the boundary the owned path relies on"
        );
    }

    #[test]
    fn shared_projection_fast_path_matches_owned_for_plain_history() {
        let thread_id = ThreadId::new();
        let items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
            completed_context_for_thread(
                thread_id,
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    #[test]
    fn shared_projection_handles_compaction_reason_initialization_rewrite_without_fallback() {
        let thread_id = ThreadId::new();
        // `injection_reason = "compaction"` makes the owned path rewrite the
        // kind to `CompactionBoundary`. A single rewrite is now materialized as
        // one owned slot in place, so the borrowed path no longer needs a
        // full-history fallback and must still match the owned projection.
        let items = vec![completed_context_for_thread(
            thread_id,
            "init-1",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        )];
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));

        // Same rewrite for the tools variant, which becomes `CompactionTools`.
        let items = vec![completed_context_for_thread(
            thread_id,
            "init-tools",
            protocol::items::InjectedContextKind::InitializationTools,
            Vec::new(),
        )];
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    #[test]
    fn shared_projection_fast_path_skips_ordinary_initialization_tools() {
        let thread_id = ThreadId::new();
        let mut tools = completed_context_for_thread(
            thread_id,
            "init-tools",
            protocol::items::InjectedContextKind::InitializationTools,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut tools
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("initialization".to_string());
        }
        let items = vec![
            tools,
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
        ];
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    #[test]
    fn shared_projection_collapses_duplicate_compaction_boundary_ids_in_place() {
        let thread_id = ThreadId::new();
        let updated_section = protocol::items::InjectedContextSection {
            id: Some("boundary-1:0".to_string()),
            kind: "other".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("compactionBoundary".to_string()),
            order: Some(0),
            label: "Instructions".to_string(),
            text: "newer payload".to_string(),
            structured: None,
        };
        // The two occurrences sit in different turns. Collapsing keeps the
        // first position but substitutes the newest payload and drops the
        // second. The borrowed fast path must reproduce the owned result
        // byte-for-byte without falling back to a full owned copy.
        let with_turn = |mut item: RolloutItem, turn_id: &str| {
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.turn_id = turn_id.to_string();
            }
            item
        };
        let items = vec![
            with_turn(
                completed_context_for_thread(
                    thread_id,
                    "boundary-1",
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    Vec::new(),
                ),
                "turn-old",
            ),
            with_turn(
                completed_user_for_thread(thread_id, "user-1", "hello"),
                "turn-middle",
            ),
            with_turn(
                completed_context_for_thread(
                    thread_id,
                    "boundary-1",
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    vec![updated_section],
                ),
                "turn-new",
            ),
        ];
        // The helper asserts borrowed == owned when no fallback is required;
        // it must now report that the borrowed path handles the collapse.
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    #[test]
    fn shared_projection_inserts_legacy_compact_summary_on_borrowed_path() {
        let thread_id = ThreadId::new();
        let items = vec![
            assistant_response("legacy summary"),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];
        // Legacy summary insertion is now materialized in place on the borrowed
        // path (only the synthesized `Compacted` slot is owned), so the probe
        // reports no fallback and the borrowed turns equal the owned projection.
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    #[test]
    fn shared_projection_drops_ordinary_initialization_before_legacy_summary_scan() {
        // The owned path removes ordinary initialization items *before*
        // scanning the prefix for a legacy summary. The borrowed path must run
        // the same ordered pipeline so it also drops the initialization before
        // the scan, then inserts the synthesized legacy summary in place while
        // keeping every other slot borrowed. It must therefore take the borrowed
        // fast path and produce turns byte-identical to the owned projection.
        let thread_id = ThreadId::new();
        let mut ordinary = completed_context_for_thread(
            thread_id,
            "ordinary-init",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut ordinary
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("initialization".to_string());
        }
        let items = vec![
            ordinary,
            assistant_response("legacy summary"),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];
        // Legacy summary insertion no longer forces the owned fallback, so the
        // borrowed path runs and matches the owned projection byte for byte.
        assert!(!assert_shared_projection_matches_owned(&items, thread_id));
    }

    /// Legacy summary insertion must stay on the borrowed fast path: only the
    /// synthesized `Compacted` slot is materialized as owned, every other slot
    /// keeps borrowing the input. The result must equal the owned projection
    /// byte for byte, and the probe must report no owned fallback.
    #[test]
    fn legacy_summary_inserts_on_borrowed_path_with_owned_parity() {
        let thread_id = ThreadId::new();
        let mut ordinary = completed_context_for_thread(
            thread_id,
            "ordinary-init",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut ordinary
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("initialization".to_string());
        }
        let items = vec![
            ordinary,
            assistant_response("legacy summary"),
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "developer context".to_string(),
                }],
                phase: None,
            }),
            RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {})),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();

        // No full owned fallback is required.
        assert!(
            !display_projection_requires_owned_rewrite(&refs, Some(thread_id)),
            "legacy summary insertion must not force the owned fallback"
        );

        let owned =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        let borrowed = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
            .expect("legacy summary must be inserted on the borrowed path");
        assert_eq!(
            turns_json(&owned),
            turns_json(&borrowed),
            "borrowed legacy-summary projection must equal the owned projection"
        );
        // The synthesized legacy summary must actually be present.
        assert!(
            serde_json::to_string(&borrowed)
                .expect("turns serialize")
                .contains("legacy summary"),
            "the inserted legacy summary text must appear in the projection"
        );
    }

    /// Runs the borrowed projection and returns the surviving references, or
    /// `None` when the pipeline would need an owned rewrite.
    fn project_borrowed_refs<'a>(
        items: &'a [RolloutItem],
        thread_id: ThreadId,
    ) -> Option<Vec<&'a RolloutItem>> {
        let slots = items.iter().map(DisplaySlot::Borrowed).collect();
        let projection = project_display_slots(slots, Some(thread_id), false);
        if projection.needs_owned {
            return None;
        }
        Some(slots_into_refs(projection.slots))
    }

    fn turns_json(turns: &[Turn]) -> serde_json::Value {
        serde_json::to_value(turns).expect("turns should serialize")
    }

    #[test]
    fn owned_clone_and_borrowed_projections_agree_byte_for_byte() {
        let thread_id = ThreadId::new();
        let items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "summary".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
            completed_context_for_thread(
                thread_id,
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let clone_turns = build_display_turns_from_rollout_items_for_thread(&items, thread_id);
        let owned_turns =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        let borrowed_turns =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
                .expect("no rewrite required");
        assert_eq!(turns_json(&clone_turns), turns_json(&owned_turns));
        assert_eq!(turns_json(&clone_turns), turns_json(&borrowed_turns));
    }

    #[test]
    fn owned_and_clone_projections_agree_for_rewrite_cases() {
        let thread_id = ThreadId::new();
        let items = vec![
            completed_context_for_thread(
                thread_id,
                "init-1",
                protocol::items::InjectedContextKind::Initialization,
                Vec::new(),
            ),
            completed_user_for_thread(thread_id, "user-1", "hello"),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let clone_turns = build_display_turns_from_rollout_items_for_thread(&items, thread_id);
        let owned_turns =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        assert_eq!(turns_json(&clone_turns), turns_json(&owned_turns));
        // A single initialization->compaction rewrite is now materialized as one
        // owned slot in place, so the borrowed path handles it without cloning
        // the whole history and must match the owned projection exactly.
        let borrowed_turns =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
                .expect("single rewrite is handled on the borrowed path");
        assert_eq!(turns_json(&clone_turns), turns_json(&borrowed_turns));
    }

    #[test]
    fn borrowed_projection_reuses_input_items_without_cloning() {
        let thread_id = ThreadId::new();
        let items = vec![
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "hi"),
        ];
        let refs = project_borrowed_refs(&items, thread_id).expect("no rewrite required");
        assert_eq!(refs.len(), items.len());
        for (projected, original) in refs.iter().zip(items.iter()) {
            assert!(
                std::ptr::eq(*projected, original),
                "borrowed projection must reuse the input items"
            );
        }
    }

    #[test]
    fn clone_on_keep_drops_ordinary_initialization_before_materializing() {
        let thread_id = ThreadId::new();
        let mut ordinary = completed_context_for_thread(
            thread_id,
            "ordinary-init",
            protocol::items::InjectedContextKind::Initialization,
            Vec::new(),
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut ordinary
            && let protocol::items::TurnItem::InjectedContext(context) = &mut event.item
        {
            context.injection_reason = Some("initialization".to_string());
        }
        let items = vec![
            ordinary,
            completed_user_for_thread(thread_id, "user-1", "hello"),
        ];
        let slots: Vec<DisplaySlot<'_>> = items.iter().map(DisplaySlot::CloneOnKeep).collect();
        let mut needs_owned = false;
        let kept = stage_filter_normalize(slots, Some(thread_id), true, &mut needs_owned);
        // The dropped initialization must not reach materialization, and the
        // surviving item must be an owned clone of the kept input.
        assert_eq!(kept.len(), 1);
        assert!(!needs_owned);
        match &kept[0] {
            DisplaySlot::Owned(item) => {
                assert_eq!(
                    serde_json::to_value(item).unwrap(),
                    serde_json::to_value(&items[1]).unwrap(),
                    "kept item is a copy of the surviving input"
                );
            }
            _ => panic!("owned slice path must materialize kept items"),
        }
    }

    #[test]
    fn shared_projection_entry_handles_single_rewrite_and_matches_owned() {
        let thread_id = ThreadId::new();
        // A compaction-reason Initialization forces an in-place kind rewrite.
        // That single item is now materialized in place, so the shared entry
        // point succeeds and must produce the same applied view as the owned
        // path. This is the production selection branch in listing.rs.
        let items = vec![
            completed_context_for_thread(
                thread_id,
                "init-1",
                protocol::items::InjectedContextKind::Initialization,
                Vec::new(),
            ),
            completed_user_for_thread(thread_id, "user-1", "hello"),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let mut thread = thread_with_turns(Vec::new());
        let projected = populate_projected_display_turns_from_shared_rollout_items(
            &mut thread,
            &refs,
            Some(thread_id),
        );
        assert!(projected, "single rewrite is handled by the shared path");

        let mut expected_thread = thread_with_turns(Vec::new());
        populate_projected_display_turns_from_owned_rollout_items(&mut expected_thread, items);
        assert_eq!(
            turns_json(&thread.turns),
            turns_json(&expected_thread.turns)
        );
    }

    /// A large history (>=100 turns) containing a single
    /// `initialization -> compaction` rewrite must be projected by the borrowed
    /// path (no full-history fallback) and match the owned projection exactly.
    #[test]
    fn large_history_single_rewrite_borrowed_path_matches_owned() {
        let thread_id = ThreadId::new();
        let items = large_rewrite_history(thread_id, /*turns*/ 120);

        let refs: Vec<&RolloutItem> = items.iter().collect();
        let owned_turns =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        assert!(
            owned_turns.len() >= 100,
            "fixture must produce a large turn list, got {}",
            owned_turns.len()
        );
        let borrowed_turns =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
                .expect("a single rewrite must not force the owned fallback");
        assert_eq!(
            turns_json(&owned_turns),
            turns_json(&borrowed_turns),
            "large-history borrowed projection must equal the owned projection"
        );
        // And the probe must agree: no full owned fallback is required.
        assert!(!display_projection_requires_owned_rewrite(
            &refs,
            Some(thread_id)
        ));
    }

    /// A *duplicate* compaction boundary is now collapsed in place on the
    /// borrowed path (newest payload moves to the first position, later copies
    /// are dropped). The borrowed output must stay byte-for-byte equal to the
    /// owned projection, and the probe must report no full owned fallback.
    #[test]
    fn duplicate_boundary_collapses_on_borrowed_path_with_owned_parity() {
        let thread_id = ThreadId::new();
        let with_turn = |mut item: RolloutItem, turn_id: &str| {
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut item {
                event.turn_id = turn_id.to_string();
            }
            item
        };
        let items = vec![
            with_turn(
                completed_context_for_thread(
                    thread_id,
                    "boundary-dup",
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    Vec::new(),
                ),
                "turn-old",
            ),
            with_turn(
                completed_user_for_thread(thread_id, "user-1", "hello"),
                "turn-middle",
            ),
            with_turn(
                completed_context_for_thread(
                    thread_id,
                    "boundary-dup",
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    vec![protocol::items::InjectedContextSection {
                        id: Some("boundary-dup:0".to_string()),
                        kind: "other".to_string(),
                        channel: Some("developer".to_string()),
                        placement: Some("compactionBoundary".to_string()),
                        order: Some(0),
                        label: "Instructions".to_string(),
                        text: "newer payload".to_string(),
                        structured: None,
                    }],
                ),
                "turn-new",
            ),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        assert!(
            !display_projection_requires_owned_rewrite(&refs, Some(thread_id)),
            "duplicate boundaries must collapse on the borrowed path, not fall back"
        );
        let borrowed = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
            .expect("borrowed path must now handle duplicate-boundary collapse");
        let owned =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        assert_eq!(
            turns_json(&borrowed),
            turns_json(&owned),
            "borrowed duplicate-boundary collapse must equal the owned projection"
        );
    }

    /// Regression for the real rollout shape (e.g. thread 01a1f87f): every turn
    /// re-records the *same* initialization display item, so the projection sees
    /// many `CompactionBoundary` items that all share one id. This used to be
    /// mistaken for duplicate boundaries and forced the full owned deep copy.
    /// The borrowed fast path must now collapse them in place and produce output
    /// byte-identical to the owned projection.
    #[test]
    fn shared_boundary_id_across_many_turns_stays_on_borrowed_path() {
        const TURNS: usize = 16;
        let thread_id = ThreadId::new();
        let shared_id = "8494e4a1-56fd-4cb0-8a25-0d4359daaa0d";
        let mut items: Vec<RolloutItem> = Vec::new();
        for turn in 0..TURNS {
            // Each turn carries its own user message (so turns stay distinct)
            // followed by a boundary item that repeats the same id. The newest
            // payload wins; the rest are dropped.
            items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
                ItemCompletedEvent {
                    thread_id,
                    turn_id: format!("turn-{turn}"),
                    item: protocol::items::TurnItem::UserMessage(
                        protocol::items::UserMessageItem {
                            id: format!("user-{turn}"),
                            content: vec![protocol::user_input::UserInput::Text {
                                text: format!("question {turn}"),
                                text_elements: Vec::new(),
                            }],
                            model_input_provenance: None,
                        },
                    ),
                    completed_at_ms: 1,
                },
            )));
            let sections = if turn == TURNS - 1 {
                vec![protocol::items::InjectedContextSection {
                    id: Some(format!("{shared_id}:0")),
                    kind: "tools".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("compactionBoundary".to_string()),
                    order: Some(0),
                    label: "Tools".to_string(),
                    text: "newest tools payload".to_string(),
                    structured: None,
                }]
            } else {
                Vec::new()
            };
            let mut boundary = completed_context_for_thread(
                thread_id,
                shared_id,
                protocol::items::InjectedContextKind::CompactionBoundary,
                sections,
            );
            if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut boundary {
                event.turn_id = format!("turn-{turn}");
            }
            items.push(boundary);
        }

        let refs: Vec<&RolloutItem> = items.iter().collect();
        // This is the whole point: the shared id must NOT force the owned copy.
        assert!(
            !display_projection_requires_owned_rewrite(&refs, Some(thread_id)),
            "shared boundary id across turns must stay on the borrowed fast path"
        );
        let borrowed = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
            .expect("borrowed path must handle shared boundary ids");
        let owned =
            build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
        assert_eq!(
            turns_json(&borrowed),
            turns_json(&owned),
            "borrowed shared-id collapse must equal the owned projection byte-for-byte"
        );
    }

    /// Parity proof required by PM: the NEW borrowed local-clone collapse must
    /// produce exactly the same `Vec<Turn>` (ids, order, item count) as the OLD
    /// full-owned algorithm, run for real via the `#[cfg(test)]` legacy entry —
    /// not a copy of the new code compared against itself.
    #[test]
    fn new_local_clone_collapse_matches_legacy_owned_algorithm_byte_for_byte() {
        let thread_id = ThreadId::new();
        // Same real shape: 3+ repeats of one boundary id, each on its own turn,
        // with the newest payload only on the last occurrence.
        for repeats in [2usize, 3, 16] {
            let shared_id = "8494e4a1-56fd-4cb0-8a25-0d4359daaa0d";
            let mut items: Vec<RolloutItem> = Vec::new();
            for turn in 0..repeats {
                items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
                    ItemCompletedEvent {
                        thread_id,
                        turn_id: format!("turn-{turn}"),
                        item: protocol::items::TurnItem::UserMessage(
                            protocol::items::UserMessageItem {
                                id: format!("user-{turn}"),
                                content: vec![protocol::user_input::UserInput::Text {
                                    text: format!("question {turn}"),
                                    text_elements: Vec::new(),
                                }],
                                model_input_provenance: None,
                            },
                        ),
                        completed_at_ms: 1,
                    },
                )));
                let sections = if turn == repeats - 1 {
                    vec![protocol::items::InjectedContextSection {
                        id: Some(format!("{shared_id}:0")),
                        kind: "tools".to_string(),
                        channel: Some("developer".to_string()),
                        placement: Some("compactionBoundary".to_string()),
                        order: Some(0),
                        label: "Tools".to_string(),
                        text: format!("newest payload after {repeats} repeats"),
                        structured: None,
                    }]
                } else {
                    Vec::new()
                };
                let mut boundary = completed_context_for_thread(
                    thread_id,
                    shared_id,
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    sections,
                );
                if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut boundary {
                    event.turn_id = format!("turn-{turn}");
                }
                items.push(boundary);
            }

            // Old algorithm (real, not self-referential).
            let legacy = build_display_turns_from_owned_rollout_items_for_thread_legacy(
                items.clone(),
                thread_id,
            );
            // New borrowed local-clone algorithm.
            let refs: Vec<&RolloutItem> = items.iter().collect();
            let new_borrowed =
                build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
                    .expect("new borrowed path must handle shared boundary ids");
            // New owned path (production) must also agree.
            let new_owned =
                build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);

            assert_eq!(
                turns_json(&new_borrowed),
                turns_json(&legacy),
                "repeats={repeats}: new borrowed must equal legacy owned"
            );
            assert_eq!(
                turns_json(&new_owned),
                turns_json(&legacy),
                "repeats={repeats}: new owned must equal legacy owned"
            );
            // Structural sanity: exactly one boundary survives, carrying the
            // newest payload; total turn count equals the input turns.
            assert_eq!(new_borrowed.len(), repeats, "one turn per input turn");
            let boundaries = new_borrowed
                .iter()
                .flat_map(|t| t.items.iter())
                .filter(|item| {
                    matches!(
                        item,
                        ThreadItem::InjectedContext {
                            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                            ..
                        }
                    )
                })
                .count();
            assert_eq!(
                boundaries, 1,
                "repeats={repeats}: exactly one boundary survives"
            );
            let newest = new_borrowed
                .iter()
                .flat_map(|t| t.items.iter())
                .find_map(|item| match item {
                    ThreadItem::InjectedContext {
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        sections,
                        ..
                    } => Some(sections),
                    _ => None,
                })
                .expect("surviving boundary must have sections");
            assert!(
                newest
                    .iter()
                    .any(|s| s.text == format!("newest payload after {repeats} repeats")),
                "repeats={repeats}: surviving boundary must carry the newest payload"
            );
        }
    }

    /// A boundary id seen exactly once is already its own newest payload, so
    /// the single-occurrence fast path keeps the slot without cloning it. That
    /// must still serialize byte-for-byte identically to the legacy owned
    /// algorithm (which always cloned).
    #[test]
    fn single_occurrence_boundary_matches_legacy_byte_for_byte() {
        let thread_id = ThreadId::new();
        let shared_id = "b1a1e3d3-0000-4000-8000-000000000001";
        let mut items: Vec<RolloutItem> = Vec::new();
        items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
            ItemCompletedEvent {
                thread_id,
                turn_id: "turn-0".into(),
                item: protocol::items::TurnItem::UserMessage(protocol::items::UserMessageItem {
                    id: "user-0".into(),
                    content: vec![protocol::user_input::UserInput::Text {
                        text: "question".into(),
                        text_elements: Vec::new(),
                    }],
                    model_input_provenance: None,
                }),
                completed_at_ms: 1,
            },
        )));
        let mut boundary = completed_context_for_thread(
            thread_id,
            shared_id,
            protocol::items::InjectedContextKind::CompactionBoundary,
            vec![protocol::items::InjectedContextSection {
                id: Some(format!("{shared_id}:0")),
                kind: "tools".to_string(),
                channel: Some("developer".to_string()),
                placement: Some("compactionBoundary".to_string()),
                order: Some(0),
                label: "Tools".to_string(),
                text: "only payload".to_string(),
                structured: None,
            }],
        );
        if let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = &mut boundary {
            event.turn_id = "turn-0".into();
        }
        items.push(boundary);

        let legacy = build_display_turns_from_owned_rollout_items_for_thread_legacy(
            items.clone(),
            thread_id,
        );
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let new_borrowed = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id))
            .expect("single-occurrence boundary must stay on borrowed path");
        let new_owned = build_display_turns_from_owned_rollout_items_for_thread(items, thread_id);
        assert_eq!(turns_json(&new_borrowed), turns_json(&legacy));
        assert_eq!(turns_json(&new_owned), turns_json(&legacy));
        // Exactly one boundary survives, carrying its own payload.
        let boundaries = new_borrowed
            .iter()
            .flat_map(|t| t.items.iter())
            .filter(|item| {
                matches!(
                    item,
                    ThreadItem::InjectedContext {
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(boundaries, 1);
    }

    /// Both `include_turns` modes must go through the cached projection helper
    /// with identical full-turn output; `include_turns=false` only clears the
    /// turns afterwards and must not change any other field.
    #[test]
    fn cached_projection_include_turns_modes_match() {
        use crate::request_processors::thread_processor::turn_projection_cache::populate_projected_display_turns_cached;
        let thread_id = ThreadId::new();
        let items = large_rewrite_history(thread_id, /*turns*/ 120);
        let arc_items: Vec<std::sync::Arc<RolloutItem>> =
            items.iter().cloned().map(std::sync::Arc::new).collect();

        let mut with_turns = thread_with_turns(Vec::new());
        populate_projected_display_turns_cached(
            &mut with_turns,
            &arc_items,
            thread_id,
            /*revision*/ 1,
            /*include_turns*/ true,
        );
        let mut without_turns = thread_with_turns(Vec::new());
        populate_projected_display_turns_cached(
            &mut without_turns,
            &arc_items,
            thread_id,
            /*revision*/ 1,
            /*include_turns*/ false,
        );

        assert!(
            with_turns.turns.len() >= 100,
            "include_turns=true must return the full turn list"
        );
        assert!(
            without_turns.turns.is_empty(),
            "include_turns=false must clear the turn list"
        );
        // Every non-turn field is identical between the two modes.
        let mut expected_without = with_turns.clone();
        expected_without.turns.clear();
        assert_eq!(without_turns, expected_without);

        // Cache hit vs miss: a second true-mode read at the same revision is a
        // hit; it must return exactly the same turns as the miss built.
        let mut hit = thread_with_turns(Vec::new());
        populate_projected_display_turns_cached(
            &mut hit,
            &arc_items,
            thread_id,
            /*revision*/ 1,
            /*include_turns*/ true,
        );
        assert_eq!(
            hit, with_turns,
            "cache hit must return the same content as the miss-built projection"
        );
    }

    /// `normalize_injected_context_for_display` (whole-item shape) and
    /// `rewrite_injected_context_kind` (mut-ref shape) must produce the same
    /// kind for both rewrite dispositions, proving the shared helper is a safe
    /// convergence for both parameter shapes.
    #[test]
    fn both_rewrite_shapes_produce_the_same_kind() {
        for (source, expected) in [
            (
                protocol::items::InjectedContextKind::Initialization,
                protocol::items::InjectedContextKind::CompactionBoundary,
            ),
            (
                protocol::items::InjectedContextKind::InitializationTools,
                protocol::items::InjectedContextKind::CompactionTools,
            ),
        ] {
            let thread_id = ThreadId::new();
            let base = completed_context_for_thread(thread_id, "id", source.clone(), Vec::new());

            // Whole-item shape (used by restore_cold_read_compaction_fact).
            let mut normalized = base.clone();
            assert!(normalize_injected_context_for_display(&mut normalized));
            let normalized_kind = injected_context_kind(&normalized);

            // Mut-ref shape (used by the slot rewrite path).
            let mut rewritten = base;
            rewrite_injected_context_kind(&mut rewritten, expected.clone());
            let rewritten_kind = injected_context_kind(&rewritten);

            assert_eq!(normalized_kind, Some(expected));
            assert_eq!(
                normalized_kind, rewritten_kind,
                "both shapes must yield the same kind for {source:?}"
            );
        }
    }

    fn injected_context_kind(item: &RolloutItem) -> Option<protocol::items::InjectedContextKind> {
        let RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) = item else {
            return None;
        };
        let protocol::items::TurnItem::InjectedContext(context) = &event.item else {
            return None;
        };
        context.kind.clone()
    }

    #[test]
    fn restore_persisted_display_turns_skips_duplicate_schedule_unsubscription() {
        let mut thread = thread_with_turns(vec![turn(
            "turn-1",
            vec![subscription_removal_item(
                "call-unsubscribe",
                "sub-schedule",
            )],
        )]);
        let persisted_turns = vec![turn(
            "active-subscriptions",
            vec![subscription_removal_item(
                "active-subscription:sub-schedule:inactive",
                "sub-schedule",
            )],
        )];

        restore_persisted_display_turns(&mut thread, &persisted_turns);

        assert_eq!(thread.turns.len(), 1);
        assert!(thread.active_subscription_items.is_none());
        assert_eq!(
            thread.turns[0].items,
            vec![subscription_removal_item(
                "call-unsubscribe",
                "sub-schedule"
            )]
        );
    }

    /// Build a `Thread` by applying both the borrowed (old) and owned (new)
    /// projection paths, and assert every field is identical. Returns the
    /// applied thread from the new path for extra assertions.
    ///
    /// Both paths run the same prune step, so this locks the `Owned` vs
    /// `CloneOnKeep` slot equivalence only; prune/metadata-shell behavior is
    /// covered by the dedicated prune tests below.
    fn assert_owned_matches_borrowed(thread_id: Option<ThreadId>, items: &[RolloutItem]) -> Thread {
        let mut old_thread = thread_with_turns(Vec::new());
        prepare_persisted_display_projection(thread_id, items).apply(&mut old_thread);
        let mut new_thread = thread_with_turns(Vec::new());
        prepare_persisted_display_projection_owned(thread_id, items.to_vec())
            .apply(&mut new_thread);
        assert_eq!(old_thread.turns, new_thread.turns, "turns must match");
        assert_eq!(old_thread.stats, new_thread.stats, "stats must match");
        assert_eq!(
            old_thread.active_subscription_items,
            new_thread.active_subscription_items
        );
        assert_eq!(
            old_thread.active_command_items,
            new_thread.active_command_items
        );
        new_thread
    }

    fn compacted(message: &str) -> RolloutItem {
        RolloutItem::Compacted(CompactedItem {
            message: message.to_string(),
            replacement_history: None,
            visible_replacement_history_len: None,
        })
    }

    #[test]
    fn owned_projection_matches_borrowed_across_three_compactions() {
        let thread_id = ThreadId::new();
        let mut items = Vec::new();
        for turn in 0..6 {
            items.push(completed_user_for_thread(
                thread_id,
                &format!("user-{turn}"),
                &format!("question {turn}"),
            ));
            items.push(completed_agent_for_thread(
                thread_id,
                &format!("agent-{turn}"),
                &format!("answer {turn}"),
            ));
            if turn % 2 == 0 {
                items.push(compacted(&format!("summary {turn}")));
                items.push(completed_context_for_thread(
                    thread_id,
                    &format!("boundary-{turn}"),
                    protocol::items::InjectedContextKind::CompactionBoundary,
                    Vec::new(),
                ));
            }
        }
        let thread = assert_owned_matches_borrowed(Some(thread_id), &items);
        // Exactly one compaction boundary survives pruning.
        let boundaries = thread
            .turns
            .iter()
            .flat_map(|t| t.items.iter())
            .filter(|item| {
                matches!(
                    item,
                    ThreadItem::InjectedContext {
                        kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                        ..
                    }
                )
            })
            .count();
        assert_eq!(boundaries, 1, "only the latest boundary should survive");
    }

    #[test]
    fn owned_projection_matches_borrowed_without_compaction() {
        let thread_id = ThreadId::new();
        let items = vec![
            completed_user_for_thread(thread_id, "user-1", "hello"),
            completed_agent_for_thread(thread_id, "agent-1", "world"),
            completed_user_for_thread(thread_id, "user-2", "again"),
            completed_agent_for_thread(thread_id, "agent-2", "reply"),
        ];
        let thread = assert_owned_matches_borrowed(Some(thread_id), &items);
        assert!(
            thread
                .turns
                .iter()
                .flat_map(|t| t.items.iter())
                .all(|item| !matches!(item, ThreadItem::ContextCompaction { .. })),
            "no compaction expected"
        );
    }

    #[test]
    fn owned_projection_matches_borrowed_when_boundary_splits_a_turn() {
        // A compaction boundary landing in the middle of a turn, immediately
        // followed by the summary echo, must keep the pair intact.
        let thread_id = ThreadId::new();
        let items = vec![
            completed_user_for_thread(thread_id, "user-1", "early"),
            completed_agent_for_thread(thread_id, "agent-1", "early reply"),
            compacted("mid-turn summary"),
            completed_context_for_thread(
                thread_id,
                "boundary-mid",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_agent_for_thread(thread_id, "agent-after", "after boundary"),
        ];
        let thread = assert_owned_matches_borrowed(Some(thread_id), &items);
        // The latest compaction marker and its summary must both survive.
        let has_marker = thread
            .turns
            .iter()
            .flat_map(|t| t.items.iter())
            .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }));
        assert!(has_marker, "latest compaction marker must survive");
    }

    /// The prune step (which the metadata-shell optimization touches) must
    /// still restore a legacy initialization fact from before the latest
    /// boundary, exactly as before. Mirrors the proven fixture shape.
    ///
    /// The source turn's items are all dropped and its status is not
    /// `InProgress`, so prune deletes the turn entirely; `restore_boundary_fact`
    /// then rebuilds it from the captured metadata shell. These assertions only
    /// have teeth while that deletion happens: if prune ever keeps an empty
    /// non-`InProgress` turn, the existing turn's own metadata is reused and
    /// this test would no longer detect a lossy shell. Non-default metadata
    /// below is a probe (e.g. `Summary` view with one item is not a reachable
    /// production combination), asserted on the rebuilt turn.
    #[test]
    fn pruning_metadata_shell_still_restores_legacy_initialization() {
        let turn = |id: &str, items: Vec<ThreadItem>| Turn {
            id: id.into(),
            items: items.into(),
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        };
        let init = |id: &str, reason: &str| ThreadItem::InjectedContext {
            id: id.into(),
            kind: Some(protocol::items::InjectedContextKind::Initialization),
            injection_reason: Some(reason.into()),
            title: "Initialization".into(),
            preview: String::new(),
            sections: Vec::new(),
        };
        let mut turns = vec![
            Turn {
                status: TurnStatus::Interrupted,
                items_view: TurnItemsView::Summary,
                error: Some(TurnError {
                    message: "interrupted during initialization".into(),
                    codex_error_info: None,
                    additional_details: Some("shell must preserve this".into()),
                }),
                started_at: Some(1_700_000_001),
                completed_at: Some(1_700_000_002),
                duration_ms: Some(1_000),
                ..turn("initialization", vec![init("init-a", "initialization")])
            },
            turn(
                "first-compact",
                vec![
                    ThreadItem::ContextCompaction {
                        id: "compact-1".into(),
                        summary: None,
                        created_at_ms: None,
                    },
                    ThreadItem::AgentMessage {
                        id: "compact-1:summary".into(),
                        text: "summary one".into(),
                        phase: None,
                        memory_citation: None,
                        created_at_ms: None,
                    },
                    init("init-b1", "compaction"),
                ],
            ),
            turn(
                "latest-compact",
                vec![
                    ThreadItem::ContextCompaction {
                        id: "compact-2".into(),
                        summary: None,
                        created_at_ms: None,
                    },
                    ThreadItem::AgentMessage {
                        id: "compact-2:summary".into(),
                        text: "summary two".into(),
                        phase: None,
                        memory_citation: None,
                        created_at_ms: None,
                    },
                ],
            ),
        ];
        prune_turns_to_latest_compaction_boundary(&mut turns);
        let init_ids = turns
            .iter()
            .flat_map(|t| t.items.iter())
            .filter_map(|item| match item {
                ThreadItem::InjectedContext {
                    id,
                    kind: Some(protocol::items::InjectedContextKind::Initialization),
                    ..
                } => Some(id.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(init_ids, vec!["init-a".to_string()]);
        assert!(
            turns
                .iter()
                .flat_map(|t| t.items.iter())
                .any(|i| i.id() == "compact-2")
        );
        let restored = turns
            .iter()
            .find(|t| t.items.iter().any(|item| item.id() == "init-a"))
            .expect("legacy initialization fact must be restored into a turn");
        assert_eq!(restored.id, "initialization");
        assert_eq!(restored.items.len(), 1, "only the boundary item is kept");
        assert_eq!(restored.status, TurnStatus::Interrupted);
        assert_eq!(restored.items_view, TurnItemsView::Summary);
        assert_eq!(
            restored.error.as_ref().map(|error| error.message.as_str()),
            Some("interrupted during initialization")
        );
        assert_eq!(restored.started_at, Some(1_700_000_001));
        assert_eq!(restored.completed_at, Some(1_700_000_002));
        assert_eq!(restored.duration_ms, Some(1_000));
    }

    /// Reverse-verification anchor: a correct prune must keep the latest
    /// compaction marker *and* its summary echo (the pair). A naive "drop
    /// everything before the marker" would lose the summary and fail here.
    #[test]
    fn prune_keeps_latest_compaction_marker_and_summary_pair() {
        let thread_id = ThreadId::new();
        let items = vec![
            completed_user_for_thread(thread_id, "user-1", "first"),
            completed_agent_for_thread(thread_id, "agent-1", "reply"),
            compacted("the surviving summary"),
            completed_context_for_thread(
                thread_id,
                "boundary-1",
                protocol::items::InjectedContextKind::CompactionBoundary,
                Vec::new(),
            ),
            completed_user_for_thread(thread_id, "user-2", "second"),
        ];
        let thread = assert_owned_matches_borrowed(Some(thread_id), &items);
        let ids: Vec<String> = thread
            .turns
            .iter()
            .flat_map(|t| t.items.iter())
            .map(|item| item.id().to_string())
            .collect();
        let has_marker = thread
            .turns
            .iter()
            .flat_map(|t| t.items.iter())
            .any(|item| matches!(item, ThreadItem::ContextCompaction { .. }));
        let has_summary = ids.iter().any(|id| id.ends_with(":summary"));
        assert!(has_marker, "latest compaction marker must survive");
        assert!(
            has_summary,
            "compaction summary echo must survive with its marker"
        );
    }
}

/// Measurement-only decomposition of the live `thread/read` turns projection
/// (`view_proj_turns`, the installed-metric hotspot at ~95ms on a large
/// thread). This does NOT assert wall-clock times (CI is noisy); it prints the
/// per-step breakdown and only pins the structural facts the investigation
/// needs: the borrowed fast path is taken, and `merge_associated_compaction_tools`
/// is a cheap scan when the fixture has no compaction facts.
///
/// Run with:
///   RUST_MIN_STACK=16777216 cargo test -p app-server --lib -- \
///     turns_projection_cost_decomposition --nocapture
///
/// No ProviderPhase gate is involved: these are plain synchronous functions, so
/// the bench needs no restart to collect.
#[cfg(test)]
mod turns_projection_cost_tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::items::AgentMessageContent;
    use protocol::items::AgentMessageItem;
    use protocol::items::InjectedContextItem;
    use protocol::items::InjectedContextKind;
    use protocol::items::TurnItem;
    use protocol::items::UserMessageItem;
    use protocol::protocol::AskForApproval;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::SandboxPolicy;
    use protocol::protocol::TurnCompleteEvent;
    use protocol::protocol::TurnStartedEvent;
    use utils_absolute_path::test_support::PathBufExt;

    /// Scale mirrors real rollout 01a1e3d3 (163MB, 8055 lines): ~100 turns,
    /// ~4 completed items/turn, ~3 commands/turn, plus per-turn context.
    /// Override the turn count via `TURNS_PROJECTION_FIXTURE_TURNS` to sweep
    /// scaling (default matches the real 01a1e3d3 rollout).
    fn fixture_turns() -> usize {
        std::env::var("TURNS_PROJECTION_FIXTURE_TURNS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100)
    }
    const ITEMS_PER_TURN: usize = 4;
    const COMMANDS_PER_TURN: usize = 3;
    /// Real turn_context rows are ~1.5MB each (dominated by the init-context
    /// snapshot: prepared_display_item + assembly each carry the full section
    /// text, with the tools section alone ~391KB and the skills section ~27KB,
    /// ~425KB of text per snapshot). 100 such rows are ~150MB of the 163MB
    /// rollout. Reproduce that so the owned-fallback deep clone cost is
    /// representative.
    const TOOLS_SECTION_TEXT_LEN: usize = 391_000;
    const SKILLS_SECTION_TEXT_LEN: usize = 27_000;

    fn big_sections(prefix: &str) -> Vec<protocol::items::InjectedContextSection> {
        // 9 sections like the real snapshot: tools (~391KB) and skills (~27KB)
        // dominate; the rest are small.
        (0..9)
            .map(|i| {
                let (kind, text_len) = match i {
                    2 => ("skills", SKILLS_SECTION_TEXT_LEN),
                    8 => ("tools", TOOLS_SECTION_TEXT_LEN),
                    _ => ("other", 1_000),
                };
                protocol::items::InjectedContextSection {
                    id: Some(format!("{prefix}:{i}")),
                    kind: kind.to_string(),
                    channel: None,
                    placement: None,
                    order: Some(i as u32),
                    label: format!("section-{i}"),
                    text: "x".repeat(text_len),
                    structured: None,
                }
            })
            .collect()
    }

    fn turn_context(turn_id: &str, context_id: &str) -> RolloutItem {
        let prepared_sections = big_sections(context_id);
        let assembly_sections = big_sections(context_id);
        RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: vec!["developer instructions ".repeat(50)],
                contextual_user_sections: Vec::new(),
                prepared_display_item: Some(InjectedContextItem {
                    id: context_id.to_string(),
                    kind: Some(InjectedContextKind::Initialization),
                    injection_reason: None,
                    title: "Init Context".to_string(),
                    preview: String::new(),
                    sections: prepared_sections,
                }),
                assembly: Some(protocol::protocol::InjectedContextEnvelope {
                    id: context_id.to_string(),
                    injection_reason: None,
                    sections: assembly_sections,
                }),
            }),
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    fn build_fixture(thread_id: ThreadId) -> Vec<RolloutItem> {
        let completed = |turn_id: &str, item: TurnItem| {
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id,
                turn_id: turn_id.to_string(),
                item,
                completed_at_ms: 1,
            }))
        };
        let turns = fixture_turns();
        let mut items: Vec<RolloutItem> = Vec::with_capacity(turns * 8);
        for turn in 0..turns {
            let turn_id = format!("turn-{turn}");
            items.push(RolloutItem::EventMsg(EventMsg::TurnStarted(
                TurnStartedEvent {
                    turn_id: turn_id.clone(),
                    started_at: Some(1_700_000_000 + turn as i64),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            )));
            items.push(turn_context(&turn_id, &format!("ctx-{turn}")));
            for i in 0..ITEMS_PER_TURN {
                if i % 2 == 0 {
                    items.push(completed(
                        &turn_id,
                        TurnItem::UserMessage(UserMessageItem {
                            id: format!("user-{turn}-{i}"),
                            content: vec![protocol::user_input::UserInput::Text {
                                text: "please continue with the task".repeat(8),
                                text_elements: Vec::new(),
                            }],
                            model_input_provenance: None,
                        }),
                    ));
                } else {
                    items.push(completed(
                        &turn_id,
                        TurnItem::AgentMessage(AgentMessageItem {
                            id: format!("agent-{turn}-{i}"),
                            content: vec![AgentMessageContent::Text {
                                text: "here is a long agent reply ".repeat(16),
                            }],
                            phase: None,
                            memory_citation: None,
                        }),
                    ));
                }
            }
            for c in 0..COMMANDS_PER_TURN {
                items.push(RolloutItem::EventMsg(EventMsg::ExecCommandBegin(
                    protocol::protocol::ExecCommandBeginEvent {
                        call_id: format!("call-{turn}-{c}"),
                        started_at_ms: 1_700_000_000,
                        process_id: Some(format!("proc-{turn}-{c}")),
                        turn_id: turn_id.clone(),
                        command: vec!["cargo".to_string(), "test".to_string()],
                        cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
                        parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                            cmd: "cargo test".to_string(),
                        }],
                        source: protocol::protocol::ExecCommandSource::Agent,
                        interaction_input: None,
                        notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
                    },
                )));
                items.push(RolloutItem::EventMsg(EventMsg::ExecCommandEnd(
                    protocol::protocol::ExecCommandEndEvent {
                        call_id: format!("call-{turn}-{c}"),
                        process_id: None,
                        turn_id: turn_id.clone(),
                        completed_at_ms: 1_700_000_001,
                        command: vec!["cargo".to_string(), "test".to_string()],
                        cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
                        parsed_cmd: Vec::new(),
                        source: protocol::protocol::ExecCommandSource::Agent,
                        interaction_input: None,
                        notify_on: None,
                        stdout: String::new(),
                        stderr: String::new(),
                        aggregated_output: String::new(),
                        exit_code: 0,
                        duration: std::time::Duration::from_millis(1),
                        formatted_output: String::new(),
                        status: protocol::protocol::ExecCommandStatus::Completed,
                    },
                )));
            }
            items.push(RolloutItem::EventMsg(EventMsg::TurnComplete(
                TurnCompleteEvent {
                    turn_id: turn_id,
                    last_agent_message: None,
                    completed_at: Some(1_700_000_001 + turn as i64),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            )));
        }
        items
    }

    /// Rough serialized size of the fixture, so the report states data scale.
    fn fixture_bytes(items: &[RolloutItem]) -> usize {
        items
            .iter()
            .filter_map(|item| serde_json::to_vec(item).ok())
            .map(|bytes| bytes.len())
            .sum()
    }

    #[test]
    #[expect(
        clippy::print_stderr,
        reason = "test emits bench/diagnostic timing output to stderr"
    )]
    fn turns_projection_cost_decomposition() {
        const ITERATIONS: u32 = 10;

        let thread_id = ThreadId::new();
        let items = build_fixture(thread_id);
        let item_count = items.len();
        let total_bytes = fixture_bytes(&items);
        let refs: Vec<&RolloutItem> = items.iter().collect();

        // Does the borrowed fast path apply, or does the cache-miss closure
        // fall back to the owned (deep-clone-everything) path? This is the
        // decisive question for the 95ms: the borrowed path never clones item
        // payloads, the owned path clones all of them.
        let borrowed_taken =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id)).is_some();

        // Warm up both paths once so allocator/page-fault effects don't
        // dominate the per-step numbers.
        let _ = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id));
        let _ = build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);

        let per = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / ITERATIONS as f64;
        let mut turn_count = 0usize;

        // --- Borrowed path (no payload clones) ---
        let mut b_total = std::time::Duration::ZERO;
        let mut b_slots = std::time::Duration::ZERO;
        let mut b_project = std::time::Duration::ZERO;
        let mut b_limit = std::time::Duration::ZERO;
        let mut b_build = std::time::Duration::ZERO;
        let mut b_merge = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let display_slots: Vec<DisplaySlot<'_>> = refs
                .iter()
                .map(|item| DisplaySlot::Borrowed(item))
                .collect();
            b_slots += t0.elapsed();
            let t1 = std::time::Instant::now();
            let DisplayProjection {
                slots: projected, ..
            } = project_display_slots(display_slots, Some(thread_id), false);
            b_project += t1.elapsed();
            let t2 = std::time::Instant::now();
            let limited: Vec<&RolloutItem> = projected.iter().map(DisplaySlot::item).collect();
            b_limit += t2.elapsed();
            let t3 = std::time::Instant::now();
            let mut turns = thread_history::build_turns_from_rollout_item_refs(&limited);
            b_build += t3.elapsed();
            let t4 = std::time::Instant::now();
            merge_associated_compaction_tools(&mut turns);
            b_merge += t4.elapsed();
            b_total += started.elapsed();
            turn_count = turns.len();
        }

        // --- Owned path (the cache-miss fallback: deep-clone every item) ---
        let mut o_total = std::time::Duration::ZERO;
        let mut o_clone = std::time::Duration::ZERO;
        let mut o_project = std::time::Duration::ZERO;
        let mut o_build = std::time::Duration::ZERO;
        let mut o_merge = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let owned: Vec<RolloutItem> = items.iter().cloned().collect();
            o_clone += t0.elapsed();
            let t1 = std::time::Instant::now();
            let projection_items =
                compact_display_projection_owned_rollout_items(owned, Some(thread_id));
            o_project += t1.elapsed();
            let t2 = std::time::Instant::now();
            let mut turns = thread_history::build_turns_from_rollout_items(&projection_items);
            o_build += t2.elapsed();
            let t3 = std::time::Instant::now();
            merge_associated_compaction_tools(&mut turns);
            o_merge += t3.elapsed();
            o_total += started.elapsed();
        }

        // --- Full cache-miss closure, exactly as `view_proj_turns` times it ---
        // `projected_display_turns_cached` on a miss runs:
        //   thread.clone() -> scratch.turns = [] -> shared populate -> apply
        // where apply runs runtime-activity + prune + place-init. This is the
        // number the installed metric reports as view_proj_turns on a miss.
        let base_thread = Thread {
            id: thread_id.to_string(),
            session_id: thread_id.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "openai".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: protocol::protocol::SessionSource::Cli.into(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        };
        let mut f_total = std::time::Duration::ZERO;
        let mut f_clone_thread = std::time::Duration::ZERO;
        let mut f_populate = std::time::Duration::ZERO;
        let mut f_owned_fallback = 0usize;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let mut scratch = base_thread.clone();
            scratch.turns = Vec::new();
            f_clone_thread += t0.elapsed();
            let t1 = std::time::Instant::now();
            let projected = populate_projected_display_turns_from_shared_rollout_items(
                &mut scratch,
                &refs,
                Some(thread_id),
            );
            if !projected {
                f_owned_fallback += 1;
                let owned: Vec<RolloutItem> = items.iter().cloned().collect();
                populate_projected_display_turns_from_owned_rollout_items(&mut scratch, owned);
            }
            f_populate += t1.elapsed();
            f_total += started.elapsed();
        }

        eprintln!(
            "turns projection cost (fixture: {item_count} items, {turn_count} turns, \
             {total_bytes} bytes (~{:.1} MB), {ITERATIONS} iters, borrowed_path_taken={borrowed_taken})",
            total_bytes as f64 / 1e6
        );
        eprintln!("-- borrowed path (no payload clones) --");
        eprintln!("  total              : {:.3} ms/iter", per(b_total));
        eprintln!("  build DisplaySlots : {:.4} ms/iter", per(b_slots));
        eprintln!("  project_display    : {:.4} ms/iter", per(b_project));
        eprintln!("  collect &refs      : {:.4} ms/iter", per(b_limit));
        eprintln!("  build_turns(refs)  : {:.4} ms/iter", per(b_build));
        eprintln!("  merge_tools        : {:.4} ms/iter", per(b_merge));
        eprintln!("-- owned path (cache-miss fallback) --");
        eprintln!("  total              : {:.3} ms/iter", per(o_total));
        eprintln!("  clone all items    : {:.3} ms/iter", per(o_clone));
        eprintln!("  project_display    : {:.3} ms/iter", per(o_project));
        eprintln!("  build_turns(owned) : {:.3} ms/iter", per(o_build));
        eprintln!("  merge_tools        : {:.4} ms/iter", per(o_merge));
        eprintln!("-- full cache-miss closure (what view_proj_turns times) --");
        eprintln!("  total              : {:.3} ms/iter", per(f_total));
        eprintln!("  thread.clone()     : {:.4} ms/iter", per(f_clone_thread));
        eprintln!("  populate+apply     : {:.3} ms/iter", per(f_populate));
        eprintln!("  owned fallback     : {f_owned_fallback}/{ITERATIONS} iters");

        assert!(
            turn_count >= fixture_turns(),
            "must project at least one turn per input turn"
        );
        // The decisive structural fact: on this fixture the borrowed fast path
        // is taken, so a 95ms projection on the real thread cannot be explained
        // by payload clones inside the borrowed path.
        assert!(
            borrowed_taken,
            "fixture must take the borrowed fast path (no duplicate boundaries / legacy summary)"
        );
        // merge_associated_compaction_tools is a cheap scan on a no-compaction
        // fixture; build_turns must dominate it.
        assert!(
            per(b_build) > per(b_merge),
            "build_turns ({:.4} ms) should dominate merge_tools ({:.4} ms)",
            per(b_build),
            per(b_merge)
        );
    }

    /// Ground-truth measurement against a real large rollout on disk. Ignored
    /// by default because it needs a specific fixture file. Run with:
    ///   TURNS_PROJECTION_REAL_ROLLOUT=<path to rollout.jsonl> \
    ///     RUST_MIN_STACK=16777216 cargo test -p app-server --lib -- \
    ///     turns_projection_real_rollout_cost --ignored --nocapture
    ///
    /// This parses the real rollout exactly as the app-server store does
    /// (one `RolloutLine` per JSON line), then times the same cache-miss
    /// closure `view_proj_turns` times, so the decomposition matches the
    /// installed 95ms max rather than a synthetic approximation.
    /// Faithful before/after for the real 01a1f87f shape: parse the rollout,
    /// materialize each `turn_context` into a full `CompactionBoundary`
    /// `ItemCompleted` (all sharing one `prepared_display_item.id`, as the
    /// display layer does), then time the OLD cache-miss closure (borrowed
    /// declines -> deep-clone every item -> owned projection) against the NEW
    /// borrowed local-clone projection.
    #[test]
    #[ignore = "requires TURNS_PROJECTION_REAL_ROLLOUT to point at a rollout.jsonl"]
    #[expect(
        clippy::print_stderr,
        reason = "test emits bench/diagnostic timing output to stderr"
    )]
    fn shared_boundary_real_rollout_before_after() {
        let Ok(path) = std::env::var("TURNS_PROJECTION_REAL_ROLLOUT") else {
            eprintln!("TURNS_PROJECTION_REAL_ROLLOUT not set; skipping");
            return;
        };
        let text = std::fs::read_to_string(&path).expect("read rollout");
        let mut real_thread_id: Option<ThreadId> = None;
        // Materialized display items: real turn_contexts become full boundary
        // ItemCompleted items (shared id), everything else passes through.
        let mut items: Vec<RolloutItem> = Vec::new();
        let mut total_bytes = 0usize;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            total_bytes += line.len();
            let Ok(parsed) = serde_json::from_str::<protocol::protocol::RolloutLine>(line) else {
                continue;
            };
            match parsed.item {
                RolloutItem::SessionMeta(meta) => {
                    if real_thread_id.is_none() {
                        real_thread_id = Some(meta.meta.id);
                    }
                    items.push(RolloutItem::SessionMeta(meta));
                }
                RolloutItem::TurnContext(ctx) => {
                    // Emit the same shape the display layer produces for a
                    // compaction-reason initialization snapshot: a full
                    // CompactionBoundary InjectedContext with the snapshot's
                    // prepared_display_item id and sections.
                    let Some(snapshot) = ctx.init_context_snapshot.clone() else {
                        items.push(RolloutItem::TurnContext(ctx));
                        continue;
                    };
                    let Some(prepared) = snapshot.prepared_display_item else {
                        items.push(RolloutItem::TurnContext(ctx));
                        continue;
                    };
                    let thread_id = real_thread_id.unwrap_or_else(ThreadId::new);
                    items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
                        ItemCompletedEvent {
                            thread_id,
                            turn_id: ctx.turn_id.unwrap_or_default(),
                            item: protocol::items::TurnItem::InjectedContext(
                                protocol::items::InjectedContextItem {
                                    id: prepared.id.clone(),
                                    kind: Some(
                                        protocol::items::InjectedContextKind::CompactionBoundary,
                                    ),
                                    injection_reason: Some("compaction".to_string()),
                                    title: prepared.title.clone(),
                                    preview: prepared.preview.clone(),
                                    sections: prepared.sections,
                                },
                            ),
                            completed_at_ms: 1,
                        },
                    )));
                }
                other => items.push(other),
            }
        }
        let thread_id = real_thread_id.unwrap_or_else(ThreadId::new);
        let item_count = items.len();
        let refs: Vec<&RolloutItem> = items.iter().collect();

        // The new borrowed path must be taken (no owned fallback).
        let borrowed_taken =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id)).is_some();

        const ITERATIONS: u32 = 5;
        let per = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / ITERATIONS as f64;

        // OLD closure: borrowed declines on duplicate boundaries -> deep-clone
        // every item (what `Arc::unwrap_or_clone` does on the live snapshot) ->
        // owned projection. This is the 70-75ms path.
        let mut old_total = std::time::Duration::ZERO;
        let mut old_clone = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let owned: Vec<RolloutItem> = items.iter().cloned().collect();
            old_clone += t0.elapsed();
            let mut turns =
                build_display_turns_from_owned_rollout_items_for_thread_legacy(owned, thread_id);
            merge_associated_compaction_tools(&mut turns);
            old_total += started.elapsed();
        }

        // NEW closure: borrowed local-clone collapse (only clones per-id
        // boundary payloads).
        let mut new_total = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let _ = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id));
            new_total += started.elapsed();
        }

        eprintln!(
            "REAL 01a1f87f shape: {item_count} display items, {:.1} MB, borrowed_taken={borrowed_taken}",
            total_bytes as f64 / 1e6
        );
        eprintln!(
            "  OLD closure (deep-clone all + owned): {:.3} ms/iter (clone {:.3} ms)",
            per(old_total),
            per(old_clone)
        );
        eprintln!(
            "  NEW closure (borrowed local-clone)  : {:.3} ms/iter",
            per(new_total)
        );
    }

    #[test]
    #[ignore = "requires TURNS_PROJECTION_REAL_ROLLOUT to point at a rollout.jsonl"]
    #[expect(
        clippy::print_stderr,
        reason = "test emits bench/diagnostic timing output to stderr"
    )]
    fn turns_projection_real_rollout_cost() {
        let Ok(path) = std::env::var("TURNS_PROJECTION_REAL_ROLLOUT") else {
            eprintln!("TURNS_PROJECTION_REAL_ROLLOUT not set; skipping");
            return;
        };
        let text = std::fs::read_to_string(&path).expect("read rollout");
        let mut items: Vec<RolloutItem> = Vec::new();
        let mut total_bytes = 0usize;
        let mut real_thread_id: Option<ThreadId> = None;
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            total_bytes += line.len();
            if let Ok(parsed) = serde_json::from_str::<protocol::protocol::RolloutLine>(line) {
                if let RolloutItem::SessionMeta(meta) = &parsed.item
                    && real_thread_id.is_none()
                {
                    real_thread_id = Some(meta.meta.id);
                }
                items.push(parsed.item);
            }
        }
        let item_count = items.len();
        let refs: Vec<&RolloutItem> = items.iter().collect();
        // Use the rollout's real thread id so the item_completed thread filter
        // (`rollout_item_matches_requested_thread`) keeps its items, exactly as
        // the live read does. A random id would drop all item_completed events.
        let thread_id = real_thread_id.unwrap_or_else(ThreadId::new);

        // Whether the real thread takes the borrowed fast path or the owned
        // (deep-clone-everything) fallback. This is the decisive question.
        let borrowed_taken =
            build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id)).is_some();

        const ITERATIONS: u32 = 3;
        let per = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / ITERATIONS as f64;
        let base_thread = Thread {
            id: thread_id.to_string(),
            session_id: thread_id.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "openai".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::NotLoaded,
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: protocol::protocol::SessionSource::Cli.into(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        };

        let mut f_total = std::time::Duration::ZERO;
        let mut f_clone_thread = std::time::Duration::ZERO;
        let mut f_populate = std::time::Duration::ZERO;
        let mut f_owned_fallback = 0usize;
        let mut turn_count = 0usize;
        let mut f_first_iter = std::time::Duration::ZERO;
        for iter in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let mut scratch = base_thread.clone();
            scratch.turns = Vec::new();
            f_clone_thread += t0.elapsed();
            let t1 = std::time::Instant::now();
            let projected = populate_projected_display_turns_from_shared_rollout_items(
                &mut scratch,
                &refs,
                Some(thread_id),
            );
            if !projected {
                f_owned_fallback += 1;
                let owned: Vec<RolloutItem> = items.iter().cloned().collect();
                populate_projected_display_turns_from_owned_rollout_items(&mut scratch, owned);
            }
            f_populate += t1.elapsed();
            let elapsed = started.elapsed();
            f_total += elapsed;
            if iter == 0 {
                f_first_iter = elapsed;
            }
            turn_count = scratch.turns.len();
        }

        // Per-step breakdown of the populate path (the borrowed fast path the
        // real threads take), mirroring the internal steps of
        // populate_projected_display_turns_from_shared_rollout_items ->
        // build_display_turns_from_borrowed_rollout_items + apply.
        let mut s_project = std::time::Duration::ZERO;
        let mut s_build = std::time::Duration::ZERO;
        let mut s_merge = std::time::Duration::ZERO;
        let mut s_apply = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let mut thread = base_thread.clone();
            let t0 = std::time::Instant::now();
            let display_slots: Vec<DisplaySlot<'_>> = refs
                .iter()
                .map(|item| DisplaySlot::Borrowed(item))
                .collect();
            let DisplayProjection {
                slots: projected, ..
            } = project_display_slots(display_slots, Some(thread_id), false);
            s_project += t0.elapsed();
            let limited: Vec<&RolloutItem> = projected.iter().map(DisplaySlot::item).collect();
            let t1 = std::time::Instant::now();
            let mut turns = thread_history::build_turns_from_rollout_item_refs(&limited);
            s_build += t1.elapsed();
            let t2 = std::time::Instant::now();
            merge_associated_compaction_tools(&mut turns);
            s_merge += t2.elapsed();
            let t3 = std::time::Instant::now();
            apply_projected_display_turns(&mut thread, turns);
            s_apply += t3.elapsed();
        }

        eprintln!(
            "REAL rollout turns projection: {item_count} items, {turn_count} turns, \
             {:.1} MB, borrowed_path_taken={borrowed_taken}",
            total_bytes as f64 / 1e6
        );
        eprintln!("  full cache-miss closure : {:.3} ms/iter", per(f_total));
        eprintln!(
            "  first iteration (cold)  : {:.3} ms",
            f_first_iter.as_secs_f64() * 1000.0
        );
        eprintln!(
            "  thread.clone()          : {:.4} ms/iter",
            per(f_clone_thread)
        );
        eprintln!("  populate+apply          : {:.3} ms/iter", per(f_populate));
        eprintln!("  owned fallback          : {f_owned_fallback}/{ITERATIONS} iters");
        eprintln!("  -- populate breakdown --");
        eprintln!("  project_display_slots   : {:.3} ms/iter", per(s_project));
        eprintln!("  build_turns_from_refs   : {:.3} ms/iter", per(s_build));
        eprintln!("  merge_compaction_tools  : {:.4} ms/iter", per(s_merge));
        eprintln!("  apply (prune+place+act) : {:.3} ms/iter", per(s_apply));

        // Forced owned path: what the cache-miss closure would cost IF the
        // borrowed fast path declined (deep-clone every item, then project).
        // Covers the possibility that the installed 95ms sample took this path.
        let mut o_total = std::time::Duration::ZERO;
        let mut o_clone = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let t0 = std::time::Instant::now();
            let owned: Vec<RolloutItem> = items.iter().cloned().collect();
            o_clone += t0.elapsed();
            let projection_items =
                compact_display_projection_owned_rollout_items(owned, Some(thread_id));
            let mut turns = thread_history::build_turns_from_rollout_items(&projection_items);
            merge_associated_compaction_tools(&mut turns);
            o_total += started.elapsed();
        }
        eprintln!("  -- forced owned fallback (hypothetical miss) --");
        eprintln!("  total                   : {:.3} ms/iter", per(o_total));
        eprintln!("  clone all items         : {:.3} ms/iter", per(o_clone));
    }

    /// Performance regression guard for the real 01a1f87f shape: many turns
    /// re-record the same prepared display item id. Before the local-clone fix
    /// this forced the owned fallback (deep clone of every item, ~100ms on a
    /// large thread); now the borrowed fast path collapses it in place.
    ///
    /// This is a *relative* assertion (borrowed must be far cheaper than a
    /// forced owned copy of the same data), not an absolute wall-clock bound, so
    /// it is stable across machines. Run with --nocapture to see the numbers.
    #[test]
    #[expect(
        clippy::print_stderr,
        reason = "test emits bench/diagnostic timing output to stderr"
    )]
    fn shared_boundary_id_projection_is_much_cheaper_than_owned_copy() {
        // Real shape (thread 01a1f87f): 20 turn_contexts, each ~2.1MB of
        // init-context sections, all sharing one prepared_display_item.id. Model
        // every turn carrying the full payload, not just the last.
        const TURNS: usize = 20;
        const SECTIONS_PER_TURN: usize = 12;
        const TURN_CONTEXT_TEXT_LEN: usize = 170_000;
        const ITERATIONS: u32 = 5;

        let thread_id = ThreadId::new();
        let shared_id = "8494e4a1-56fd-4cb0-8a25-0d4359daaa0d";
        // Each turn: a real-size turn_context carrying the shared prepared
        // display item, plus a user message so turns stay distinct. This is the
        // normal "every turn records the same initialization display item"
        // shape that used to trip the owned fallback.
        let mut items: Vec<RolloutItem> = Vec::new();
        for turn in 0..TURNS {
            items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
                ItemCompletedEvent {
                    thread_id,
                    turn_id: format!("turn-{turn}"),
                    item: protocol::items::TurnItem::UserMessage(
                        protocol::items::UserMessageItem {
                            id: format!("user-{turn}"),
                            content: vec![protocol::user_input::UserInput::Text {
                                text: format!("question {turn}"),
                                text_elements: Vec::new(),
                            }],
                            model_input_provenance: None,
                        },
                    ),
                    completed_at_ms: 1,
                },
            )));
            items.push(RolloutItem::EventMsg(EventMsg::ItemCompleted(
                ItemCompletedEvent {
                    thread_id,
                    turn_id: format!("turn-{turn}"),
                    item: protocol::items::TurnItem::InjectedContext(
                        protocol::items::InjectedContextItem {
                            id: shared_id.to_string(),
                            kind: Some(protocol::items::InjectedContextKind::CompactionBoundary),
                            injection_reason: Some("compaction".to_string()),
                            title: "Compaction Boundary".to_string(),
                            preview: String::new(),
                            sections: (0..SECTIONS_PER_TURN)
                                .map(|s| protocol::items::InjectedContextSection {
                                    id: Some(format!("{shared_id}:{s}")),
                                    kind: if s == 0 {
                                        "tools".to_string()
                                    } else {
                                        "other".to_string()
                                    },
                                    channel: Some("developer".to_string()),
                                    placement: Some("compactionBoundary".to_string()),
                                    order: Some(s as u32),
                                    label: format!("section-{s}"),
                                    text: "x".repeat(TURN_CONTEXT_TEXT_LEN),
                                    structured: None,
                                })
                                .collect(),
                        },
                    ),
                    completed_at_ms: 1,
                },
            )));
        }
        let refs: Vec<&RolloutItem> = items.iter().collect();

        // The borrowed path must be taken (no owned fallback).
        assert!(
            !display_projection_requires_owned_rewrite(&refs, Some(thread_id)),
            "shared boundary id must stay on the borrowed fast path"
        );
        // Warm up.
        let _ = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id));
        let _ = build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);

        let mut borrowed_total = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let _ = build_display_turns_from_borrowed_rollout_items(&refs, Some(thread_id));
            borrowed_total += started.elapsed();
        }
        let mut owned_total = std::time::Duration::ZERO;
        for _ in 0..ITERATIONS {
            let started = std::time::Instant::now();
            let _ =
                build_display_turns_from_owned_rollout_items_for_thread(items.clone(), thread_id);
            owned_total += started.elapsed();
        }
        let borrowed_ms = borrowed_total.as_secs_f64() * 1000.0 / ITERATIONS as f64;
        let owned_ms = owned_total.as_secs_f64() * 1000.0 / ITERATIONS as f64;
        eprintln!(
            "shared-boundary projection: borrowed {borrowed_ms:.3} ms vs owned {owned_ms:.3} ms \
             ({TURNS} turns, {TURN_CONTEXT_TEXT_LEN}B payload/turn)"
        );

        // The borrowed path only clones the per-id boundary payload; the owned
        // path deep-clones every item. On this fixture that is a large gap. We
        // assert a conservative factor so machine noise cannot flake it.
        assert!(
            borrowed_ms * 3.0 < owned_ms,
            "borrowed projection ({borrowed_ms:.3} ms) must be far cheaper than the owned deep \
             copy ({owned_ms:.3} ms)"
        );
    }
}

/// Regression tests for moving the cold `thread/read` display projection and
/// apply onto the blocking pool: parity, blocking-thread identity, and the
/// worker-availability (ticker) property.
#[cfg(test)]
mod cold_display_offload_tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::protocol::CompactedItem;
    use protocol::protocol::ContextCompactedEvent;
    use protocol::protocol::EventMsg;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::SessionMeta;
    use protocol::protocol::SessionMetaLine;
    use protocol::protocol::TurnCompleteEvent;
    use protocol::protocol::TurnStartedEvent;
    use protocol::subscriptions::PersistedSubscription;
    use utils_absolute_path::test_support::PathBufExt;

    fn thread_id() -> ThreadId {
        ThreadId::from_string("01a1f87f-8fd4-7f33-a593-c3ab66dc2581").expect("thread id")
    }

    fn agent_message(id: &str, turn_id: &str, text: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: thread_id(),
            turn_id: turn_id.to_string(),
            item: protocol::items::TurnItem::AgentMessage(protocol::items::AgentMessageItem {
                id: id.to_string(),
                content: vec![protocol::items::AgentMessageContent::Text {
                    text: text.to_string(),
                }],
                phase: None,
                memory_citation: None,
            }),
            completed_at_ms: 3_002,
        }))
    }

    fn turn_started(turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: Some(128_000),
            collaboration_mode_kind: Default::default(),
        }))
    }

    fn turn_complete(turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: turn_id.to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        }))
    }

    fn compaction_boundary() -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ContextCompacted(ContextCompactedEvent {}))
    }

    /// TurnContext carrying an init-context snapshot (exercises the projection's
    /// TurnContext slim/keep path).
    fn turn_context(turn_id: &str) -> RolloutItem {
        RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "mock-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: Some("user instructions".to_string()),
            developer_instructions: Some("developer instructions".to_string()),
            init_context_snapshot: None,
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    /// Fixture mixing TurnContext rows, a legacy compaction summary prefix (a
    /// `Compacted` row), a compaction-boundary event, and ordinary turns — the
    /// shapes the projection's filter/collapse/legacy-summary stages branch on.
    fn fixture() -> Vec<RolloutItem> {
        let mut items = vec![
            RolloutItem::Compacted(CompactedItem {
                message: "legacy summary text".to_string(),
                replacement_history: None,
                visible_replacement_history_len: None,
            }),
            turn_context("turn-0"),
        ];
        for t in 0..3 {
            let turn_id = format!("turn-{t}");
            items.push(turn_started(&turn_id));
            items.push(turn_context(&turn_id));
            items.push(agent_message(&format!("msg-{t}"), &turn_id, "hello"));
            if t == 1 {
                items.push(compaction_boundary());
            }
            items.push(turn_complete(&turn_id));
        }
        items
    }

    fn empty_thread() -> Thread {
        Thread {
            id: thread_id().to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    /// Recursively sort object keys so HashMap-backed fields (`agents_states`)
    /// compare by value, not by randomized iteration order.
    fn canonical(value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Object(map) => {
                let mut keys: Vec<_> = map.keys().cloned().collect();
                keys.sort();
                let mut out = serde_json::Map::new();
                for k in keys {
                    out.insert(k.clone(), canonical(&map[&k]));
                }
                serde_json::Value::Object(out)
            }
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.iter().map(canonical).collect())
            }
            other => other.clone(),
        }
    }

    fn canonical_bytes(thread: &Thread) -> Vec<u8> {
        let value = serde_json::to_value(thread).expect("serialize thread");
        serde_json::to_vec(&canonical(&value)).expect("canonical bytes")
    }

    /// Inline reference: what the cold path did before the offload — prepare the
    /// borrowed projection, then apply it to a fresh loaded thread.
    fn inline_loaded_thread(items: &[RolloutItem]) -> Thread {
        let display = prepare_persisted_display_projection(Some(thread_id()), items);
        let mut thread = empty_thread();
        display.apply(&mut thread);
        thread
    }

    /// The offloaded prepare + apply must produce a loaded thread byte-identical
    /// (canonicalized) to the inline path.
    #[tokio::test]
    async fn offloaded_display_matches_inline_canonical_bytes() {
        let items = fixture();
        let inline = inline_loaded_thread(&items);

        let prepared = prepare_cold_display_blocking(thread_id(), items).await;
        assert_eq!(
            prepared.has_history_subscriptions,
            history_has_active_subscriptions(&[]),
            "no subscriptions in fixture"
        );
        let offloaded = apply_cold_display_blocking(empty_thread(), prepared.display).await;

        assert_eq!(
            canonical_bytes(&inline),
            canonical_bytes(&offloaded),
            "offloaded prepare+apply must match the inline path byte-for-byte after canonicalization"
        );
    }

    /// `cache_usage` must be produced identically on the blocking task.
    #[tokio::test]
    async fn offloaded_cache_usage_matches_inline() {
        let items = fixture();
        let inline = thread_service::cache_usage_from_rollout(&thread_id().to_string(), &items);
        let prepared = prepare_cold_display_blocking(thread_id(), items).await;
        assert_eq!(
            serde_json::to_value(&prepared.cache_usage).unwrap(),
            serde_json::to_value(&inline).unwrap(),
        );
    }

    /// `has_history_subscriptions` must reflect the latest `session_meta`'s
    /// non-empty subscriptions, not just the (trivially false) empty case.
    #[tokio::test]
    async fn offloaded_reports_active_subscriptions() {
        let mut items = fixture();
        items.insert(
            0,
            RolloutItem::SessionMeta(SessionMetaLine {
                meta: SessionMeta {
                    subscriptions: Some(vec![PersistedSubscription::EventCommand {
                        subscription_id: "sub-command".to_string(),
                        command: "tail -f log".to_string(),
                        cwd: None,
                        label: Some("logs".to_string()),
                    }]),
                    ..SessionMeta::default()
                },
                git: None,
            }),
        );
        assert!(history_has_active_subscriptions(&items));
        let prepared = prepare_cold_display_blocking(thread_id(), items).await;
        assert!(
            prepared.has_history_subscriptions,
            "prepared flag must surface active subscriptions from the rollout"
        );
    }

    /// A snapshot containing only legacy `Schedule` entries must not look like
    /// an active event subscription; scheduling is client-owned now.
    #[tokio::test]
    async fn offloaded_ignores_legacy_schedule_only_subscriptions() {
        let mut items = fixture();
        items.insert(
            0,
            RolloutItem::SessionMeta(SessionMetaLine {
                meta: SessionMeta {
                    subscriptions: Some(vec![PersistedSubscription::Schedule {
                        subscription_id: "legacy-schedule".to_string(),
                        schedule: None,
                        label: Some("standup".to_string()),
                        message: None,
                    }]),
                    ..SessionMeta::default()
                },
                git: None,
            }),
        );
        assert!(
            !history_has_active_subscriptions(&items),
            "schedule-only snapshots must not count as active subscriptions"
        );
        let prepared = prepare_cold_display_blocking(thread_id(), items).await;
        assert!(
            !prepared.has_history_subscriptions,
            "prepared flag must not surface schedule-only subscriptions"
        );
    }

    /// A larger fixture so a single-threaded runtime's worker is busy long
    /// enough that an inline (synchronous) projection starves a co-scheduled
    /// task, while an offloaded one leaves the worker free to run it.
    fn large_fixture() -> Vec<RolloutItem> {
        let filler = "x".repeat(64 * 1024);
        let mut items = Vec::new();
        for t in 0..200 {
            let turn_id = format!("turn-{t}");
            items.push(turn_started(&turn_id));
            items.push(RolloutItem::TurnContext(
                protocol::protocol::TurnContextItem {
                    turn_id: Some(turn_id.clone()),
                    trace_id: None,
                    cwd: std::path::PathBuf::from("/tmp"),
                    current_date: None,
                    timezone: None,
                    approval_policy: protocol::protocol::AskForApproval::Never,
                    sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
                    permission_profile: None,
                    network: None,
                    file_system_sandbox_policy: None,
                    model: "mock-model".to_string(),
                    personality: None,
                    collaboration_mode: None,
                    effort: None,
                    summary: protocol::config_types::ReasoningSummary::Auto,
                    user_instructions: Some(filler.clone()),
                    developer_instructions: Some(filler.clone()),
                    init_context_snapshot: None,
                    final_output_json_schema: None,
                    truncation_policy: None,
                },
            ));
            items.push(agent_message(&format!("msg-{t}"), &turn_id, "hello"));
            items.push(turn_complete(&turn_id));
        }
        items
    }

    /// Count how many times a 1ms-sleeping ticker task gets to run on the async
    /// worker while `work` executes. On a single-threaded runtime an inline
    /// synchronous `work` blocks the worker (counter stays 0), whereas a
    /// `spawn_blocking`-backed `work` frees it (counter advances).
    async fn ticks_during<F, Fut>(work: F) -> u64
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = ()>,
    {
        let ticks = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let writer = std::sync::Arc::clone(&ticks);
        let ticker = tokio::spawn(async move {
            loop {
                writer.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                tokio::task::yield_now().await;
            }
        });
        // Let the ticker start and observe it is runnable.
        tokio::task::yield_now().await;
        ticks.store(0, std::sync::atomic::Ordering::SeqCst);
        work().await;
        let observed = ticks.load(std::sync::atomic::Ordering::SeqCst);
        ticker.abort();
        observed
    }

    /// The offload must free the async worker during prepare and apply, while
    /// the pre-offload inline path starved it. This is the property the change
    /// exists for: concurrent reads/listeners keep progressing on a cold resume.
    #[tokio::test(flavor = "current_thread")]
    async fn offload_frees_worker_that_inline_blocks() {
        let items = large_fixture();

        // Inline: run the projection synchronously on the worker.
        let inline_items = items.clone();
        let inline_ticks = ticks_during(|| async {
            let display = prepare_persisted_display_projection(Some(thread_id()), &inline_items);
            let mut thread = empty_thread();
            display.apply(&mut thread);
        })
        .await;
        assert_eq!(
            inline_ticks, 0,
            "an inline projection must block the single async worker (ticker cannot run)"
        );

        // Offloaded: the same work on the blocking pool.
        let offload_ticks = ticks_during(|| async {
            let prepared = prepare_cold_display_blocking(thread_id(), items).await;
            let _ = apply_cold_display_blocking(empty_thread(), prepared.display).await;
        })
        .await;
        assert!(
            offload_ticks > 0,
            "an offloaded projection must leave the async worker free to run the ticker"
        );
    }
}

#[cfg(test)]
mod effective_init_context_display_tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::TurnContextItem;
    use utils_absolute_path::test_support::PathBufExt;

    const THREAD_ID: &str = "01a277cc-1d42-74f0-9aed-6ebfa42ee92b";
    const CONTEXT_ID: &str = "d14a7860-b6ce-4e2e-936b-cc48055fc311";

    fn thread_id() -> ThreadId {
        ThreadId::from_string(THREAD_ID).expect("thread id")
    }

    fn context_item(sections: usize) -> protocol::items::InjectedContextItem {
        protocol::items::InjectedContextItem {
            id: CONTEXT_ID.to_string(),
            kind: Some(protocol::items::InjectedContextKind::Initialization),
            injection_reason: Some("initialization".to_string()),
            title: "Initialization Context".to_string(),
            preview: format!("{sections} sections"),
            sections: (0..sections)
                .map(|order| protocol::items::InjectedContextSection {
                    id: Some(format!("{CONTEXT_ID}:{order}")),
                    kind: "other".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("initialContext".to_string()),
                    order: Some(order as u32),
                    label: format!("Section {order}"),
                    text: format!("body {order}"),
                    structured: None,
                })
                .collect(),
        }
    }

    fn turn_context(turn_id: &str, sections: usize) -> RolloutItem {
        RolloutItem::TurnContext(TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::Never,
            sandbox_policy: protocol::protocol::SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: Vec::new(),
                contextual_user_sections: Vec::new(),
                prepared_display_item: Some(context_item(sections)),
                assembly: None,
            }),
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    fn item_completed(turn_id: &str, sections: usize) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: thread_id(),
            turn_id: turn_id.to_string(),
            item: protocol::items::TurnItem::InjectedContext(context_item(sections)),
            completed_at_ms: 1,
        }))
    }

    fn turns_with(items: &[RolloutItem]) -> Vec<Turn> {
        build_display_turns_from_rollout_items(items)
    }

    #[test]
    fn ordinary_initialization_is_filtered_from_display_turns() {
        // The precondition for the restore: the effective id is not in the
        // projected turns until it is restored explicitly.
        let items = vec![
            turn_context("auto-compact-0", 7),
            item_completed("auto-compact-0", 9),
        ];
        let turns = turns_with(&items);
        assert!(
            turns
                .iter()
                .flat_map(|turn| &turn.items)
                .all(|item| !matches!(
                    item,
                    ThreadItem::InjectedContext { id, .. } if id == CONTEXT_ID
                ))
        );
    }

    #[test]
    fn effective_init_context_display_item_prefers_newest_full_payload() {
        let items = vec![
            turn_context("auto-compact-0", 7),
            item_completed("auto-compact-0", 9),
        ];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let item = effective_init_context_display_item(&refs, CONTEXT_ID).expect("display item");
        let ThreadItem::InjectedContext {
            id, kind, sections, ..
        } = item
        else {
            panic!("expected an injected context item");
        };
        assert_eq!(id, CONTEXT_ID);
        assert_eq!(
            kind,
            Some(protocol::items::InjectedContextKind::Initialization)
        );
        assert_eq!(sections.len(), 9);
    }

    #[test]
    fn effective_init_context_display_item_falls_back_to_turn_context_snapshot() {
        let items = vec![turn_context("auto-compact-0", 7)];
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let item = effective_init_context_display_item(&refs, CONTEXT_ID).expect("display item");
        assert_eq!(item.id(), CONTEXT_ID);
        let ThreadItem::InjectedContext { sections, .. } = item else {
            panic!("expected an injected context item");
        };
        assert_eq!(sections.len(), 7);
    }

    #[test]
    fn restore_effective_init_context_display_fact_inserts_item_and_is_idempotent() {
        let items = vec![
            turn_context("auto-compact-0", 7),
            item_completed("auto-compact-0", 9),
        ];
        let mut thread = Thread {
            id: THREAD_ID.to_string(),
            session_id: THREAD_ID.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        };
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let item = effective_init_context_display_item(&refs, CONTEXT_ID).expect("display item");
        restore_effective_init_context_display_fact(
            &mut thread,
            item,
            CONTEXT_ID,
            "auto-compact-0",
        );
        let injected: Vec<&ThreadItem> = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(
                |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == CONTEXT_ID),
            )
            .collect();
        assert_eq!(
            injected.len(),
            1,
            "the effective init context is restored once"
        );
        assert_eq!(thread.turns.len(), 1);
        assert_eq!(thread.turns[0].id, "auto-compact-0");
        assert_eq!(thread.turns[0].items_view, TurnItemsView::Full);
        assert_eq!(
            thread.turns[0].status,
            TurnStatus::Completed,
            "a synthetic initialization turn is completed, not in progress"
        );

        // Second call is a no-op (no duplicate injected context).
        let refs: Vec<&RolloutItem> = items.iter().collect();
        let item = effective_init_context_display_item(&refs, CONTEXT_ID).expect("display item");
        restore_effective_init_context_display_fact(
            &mut thread,
            item,
            CONTEXT_ID,
            "auto-compact-0",
        );
        let injected_count = thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .filter(
                |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == CONTEXT_ID),
            )
            .count();
        assert_eq!(injected_count, 1);
    }

    #[test]
    fn restore_effective_init_context_display_fact_prepends_to_matching_turn() {
        let mut thread = Thread {
            id: THREAD_ID.to_string(),
            session_id: THREAD_ID.to_string(),
            forked_from_id: None,
            preview: String::new(),
            ephemeral: false,
            model_provider: "mock_provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 1,
            updated_at: 1,
            lifecycle_status: ThreadLifecycleStatus::completed(None),
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli,
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            role_description: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: vec![Turn {
                id: "real-turn".to_string(),
                items: vec![ThreadItem::Plan {
                    id: "plan-1".to_string(),
                    text: "plan".to_string(),
                }].into(),
                items_view: TurnItemsView::Summary,
                status: TurnStatus::Completed,
                error: None,
                started_at: Some(1),
                completed_at: Some(2),
                duration_ms: Some(1),
            }],
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        };
        let item = thread_item_from_injected_context(&context_item(9));
        restore_effective_init_context_display_fact(&mut thread, item, CONTEXT_ID, "real-turn");
        assert_eq!(
            thread.turns.len(),
            1,
            "existing turn is reused, not duplicated"
        );
        assert_eq!(thread.turns[0].id, "real-turn");
        assert!(
            matches!(
                &thread.turns[0].items[0],
                ThreadItem::InjectedContext { id, .. } if id == CONTEXT_ID
            ),
            "the init context is placed first in the turn"
        );
        assert_eq!(thread.turns[0].items_view, TurnItemsView::Full);
    }
}
