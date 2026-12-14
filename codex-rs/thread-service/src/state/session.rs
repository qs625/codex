//! Session-wide mutable state.

use sandboxing_api::policy_transforms::merge_permission_profiles;
use protocol::models::AdditionalPermissionProfile;
use protocol::models::ResponseItem;
use std::collections::HashMap;
use std::collections::HashSet;

use crate::session::PreviousTurnSettings;
use crate::session::session::SessionConfiguration;
use crate::session_startup_prewarm::SessionStartupPrewarmHandle;
use context_manager::ContextManager;
use protocol::protocol::RateLimitSnapshot;
use protocol::protocol::ThreadContextUsage;
use protocol::protocol::ThreadSkill;
use protocol::protocol::TokenUsage;
use protocol::protocol::TokenUsageInfo;
use protocol::protocol::TurnContextItem;

/// Inputs that decide the result of a context-usage projection.
///
/// The history's own [`context_manager::ContextManager::usage_revision`]
/// covers every history mutation (append, rewrite, removal, in-place image
/// rewrite, token info, registered tool metadata, reasoning replay). Everything
/// else here is session-owned and has no revision of its own, so it is compared
/// by value.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct ContextUsageCacheKey {
    usage_revision: u64,
    compact_window_start: Option<usize>,
    thread_skills: Vec<ThreadSkill>,
    server_reasoning_included: Option<bool>,
    retain_reasoning: bool,
    /// `model_auto_compact_ratio` as raw bits. The projection derives
    /// `compact_trigger_tokens` from this ratio, and a config refresh can change
    /// it without touching the history revision, so it must be part of the key.
    compact_ratio_bits: u64,
}

/// Last computed context usage, valid only while `key` still matches.
pub(crate) struct ContextUsageCacheEntry {
    pub(crate) key: ContextUsageCacheKey,
    pub(crate) usage: ThreadContextUsage,
    /// Number of times this entry has been reused. Test-only evidence that the
    /// cache actually served a read.
    #[cfg(test)]
    pub(crate) hits: u64,
}

/// Persistent, session-scoped state previously stored directly on `Session`.
pub(crate) struct SessionState {
    pub(crate) session_configuration: SessionConfiguration,
    /// Bumped in the same critical section that assigns
    /// `session_configuration`. A turn built outside `settings_update_lock`
    /// compares this to detect that its snapshot was superseded.
    pub(crate) settings_revision: u64,
    /// Bumped once a settings mutation's in-lock side effects (hooks, proxy,
    /// shell snapshot, caches) have completed. Together with
    /// `settings_revision` this prevents a turn from publishing a snapshot
    /// whose configuration is newer than its hooks.
    pub(crate) settings_commit_revision: u64,
    pub(crate) history: ContextManager,
    pub(crate) capacity_sample_attempted: bool,
    compact_window_start: Option<usize>,
    pub(crate) latest_rate_limits: Option<RateLimitSnapshot>,
    pub(crate) server_reasoning_included: Option<bool>,
    pub(crate) dependency_env: HashMap<String, String>,
    pub(crate) mcp_dependency_prompted: HashSet<String>,
    /// Settings used by the latest regular user turn, used for turn-to-turn
    /// model handling on subsequent regular turns (including full-context
    /// reinjection after resume or `/compact`).
    previous_turn_settings: Option<PreviousTurnSettings>,
    /// Startup prewarmed session prepared during session initialization.
    pub(crate) startup_prewarm: Option<SessionStartupPrewarmHandle>,
    /// Whether a startup prewarm has ever been scheduled for this session.
    ///
    /// `startup_prewarm` is consumed by the first turn, so it cannot answer
    /// "was one already arranged". Without this flag every later turn would
    /// schedule a fresh prewarm and redo tool and prompt construction for no
    /// benefit.
    pub(crate) startup_prewarm_scheduled: bool,
    pub(crate) active_connector_selection: HashSet<String>,
    pub(crate) thread_skills: Vec<ThreadSkill>,
    pub(crate) pending_session_start_source: Option<hooks_api::SessionStartSource>,
    granted_permissions: Option<AdditionalPermissionProfile>,
    next_turn_is_first: bool,
    /// Cached context-usage projection for `usage_snapshot`.
    ///
    /// Cleared implicitly by the key comparison: every input that can change
    /// the result is part of [`ContextUsageCacheKey`].
    pub(crate) context_usage_cache: Option<ContextUsageCacheEntry>,
}

#[derive(Clone)]
pub(crate) struct InMemoryHistorySnapshot {
    pub(crate) items: Vec<ResponseItem>,
    pub(crate) reference_context_item: Option<TurnContextItem>,
    pub(crate) compact_window_start: Option<usize>,
}

impl SessionState {
    /// Create a new session state mirroring previous `State::default()` semantics.
    pub(crate) fn new(session_configuration: SessionConfiguration) -> Self {
        let history = ContextManager::new();
        Self {
            session_configuration,
            settings_revision: 0,
            settings_commit_revision: 0,
            history,
            capacity_sample_attempted: false,
            compact_window_start: None,
            latest_rate_limits: None,
            server_reasoning_included: None,
            dependency_env: HashMap::new(),
            mcp_dependency_prompted: HashSet::new(),
            previous_turn_settings: None,
            startup_prewarm: None,
            startup_prewarm_scheduled: false,
            active_connector_selection: HashSet::new(),
            thread_skills: Vec::new(),
            pending_session_start_source: None,
            granted_permissions: None,
            next_turn_is_first: true,
            context_usage_cache: None,
        }
    }

    // History helpers
    pub(crate) fn bump_settings_revision(&mut self) -> u64 {
        self.settings_revision = self.settings_revision.wrapping_add(1);
        self.settings_revision
    }

    pub(crate) fn bump_settings_commit_revision(&mut self) -> u64 {
        // Commit revision tracks the assignment revision it has caught up to, so
        // `settings_commit_revision == settings_revision` means "fully
        // committed". A snapshot taken mid-commit is therefore detectable.
        self.settings_commit_revision = self.settings_revision;
        self.settings_commit_revision
    }

    pub(crate) fn record_prepared<I>(&mut self, prepared: I)
    where
        I: IntoIterator<Item = ResponseItem>,
    {
        self.history.record_prepared(prepared);
    }

    pub(crate) fn previous_turn_settings(&self) -> Option<PreviousTurnSettings> {
        self.previous_turn_settings.clone()
    }
    pub(crate) fn set_previous_turn_settings(
        &mut self,
        previous_turn_settings: Option<PreviousTurnSettings>,
    ) {
        self.previous_turn_settings = previous_turn_settings;
    }

    pub(crate) fn set_next_turn_is_first(&mut self, value: bool) {
        self.next_turn_is_first = value;
    }

    pub(crate) fn take_next_turn_is_first(&mut self) -> bool {
        let is_first_turn = self.next_turn_is_first;
        self.next_turn_is_first = false;
        is_first_turn
    }

    pub(crate) fn clone_history(&self) -> ContextManager {
        self.history.clone()
    }

    pub(crate) fn history_len(&self) -> usize {
        self.history.raw_items().len()
    }

    pub(crate) fn clone_in_memory_history_snapshot(&self) -> InMemoryHistorySnapshot {
        InMemoryHistorySnapshot {
            items: self.history.raw_items().to_vec(),
            reference_context_item: self.history.reference_context_item(),
            compact_window_start: self.compact_window_start,
        }
    }

    pub(crate) fn restore_in_memory_history_snapshot(&mut self, snapshot: InMemoryHistorySnapshot) {
        self.history.replace(snapshot.items);
        self.history
            .set_reference_context_item(snapshot.reference_context_item);
        self.compact_window_start = snapshot.compact_window_start;
    }

    pub(crate) fn replace_in_memory_history_for_compact_prefix(
        &mut self,
        items: Vec<ResponseItem>,
    ) {
        let compact_window_start = self
            .compact_window_start
            .map(|start| start.min(items.len()));
        self.history.replace(items);
        self.compact_window_start = compact_window_start;
    }

    /// Shift `compact_window_start` left by the number of removed indices that
    /// were strictly before it, so the cursor keeps pointing at the same
    /// logical boundary after an in-place removal.
    ///
    /// Only removals strictly before the start move the boundary; a removal at
    /// or after it leaves the start unchanged. The start never grows and never
    /// turns `None` into `Some`.
    pub(crate) fn shift_compact_window_start_for_removed_indices(
        &mut self,
        removed_indices: &[usize],
    ) {
        if let Some(start) = self.compact_window_start {
            let removed_before_start = removed_indices
                .iter()
                .filter(|index| **index < start)
                .count();
            self.compact_window_start = Some(start.saturating_sub(removed_before_start));
        }
    }

    pub(crate) fn replace_history_with_compact_window_start(
        &mut self,
        items: Vec<ResponseItem>,
        reference_context_item: Option<TurnContextItem>,
        compact_window_start: Option<usize>,
    ) {
        let clamped_window_start = compact_window_start.map(|start| start.min(items.len()));
        self.history.replace(items);
        self.history
            .set_reference_context_item(reference_context_item);
        self.compact_window_start = clamped_window_start;
    }

    pub(crate) fn set_token_info(&mut self, info: Option<TokenUsageInfo>) {
        self.history.set_token_info(info);
    }

    pub(crate) fn set_recomputed_token_info(&mut self, info: TokenUsageInfo) {
        self.history.set_recomputed_token_info(info);
    }

    pub(crate) fn set_reference_context_item(&mut self, item: Option<TurnContextItem>) {
        self.history.set_reference_context_item(item);
    }

    pub(crate) fn reference_context_item(&self) -> Option<TurnContextItem> {
        self.history.reference_context_item()
    }

    pub(crate) fn reference_user_instructions_view(
        &self,
    ) -> Option<context_manager::ReferenceUserInstructionsView> {
        self.history.reference_user_instructions_view()
    }

    pub(crate) fn reference_context_item_slim(&self) -> Option<TurnContextItem> {
        self.history.reference_context_item_slim()
    }

    pub(crate) fn set_reference_context_item_preserving_prepared(
        &mut self,
        item: TurnContextItem,
    ) {
        self.history
            .set_reference_context_item_preserving_prepared(item);
    }

    pub(crate) fn compact_replacement_history_len(&self) -> Option<usize> {
        self.compact_window_start
    }

    /// Test-only: move the compact window without touching the history, so a
    /// test can prove the cache key tracks this session-owned input on its own.
    #[cfg(test)]
    pub(crate) fn set_compact_window_start_for_test(&mut self, start: Option<usize>) {
        self.compact_window_start = start;
    }

    // Token/rate limit helpers
    pub(crate) fn update_token_info_from_usage(
        &mut self,
        usage: &TokenUsage,
        model_context_window: Option<i64>,
    ) {
        self.history.update_token_info(usage, model_context_window);
    }

    pub(crate) fn token_info(&self) -> Option<TokenUsageInfo> {
        self.history.token_info()
    }

    pub(crate) fn set_rate_limits(&mut self, snapshot: RateLimitSnapshot) {
        self.latest_rate_limits = Some(merge_rate_limit_fields(
            self.latest_rate_limits.as_ref(),
            snapshot,
        ));
    }

    pub(crate) fn token_info_and_rate_limits(
        &self,
    ) -> (Option<TokenUsageInfo>, Option<RateLimitSnapshot>) {
        (self.token_info(), self.latest_rate_limits.clone())
    }

    pub(crate) fn set_token_usage_full(&mut self, context_window: i64) {
        self.history.set_token_usage_full(context_window);
    }

    pub(crate) fn set_server_reasoning_coverage(&mut self, included: Option<bool>) {
        self.server_reasoning_included = included;
    }

    pub(crate) fn server_reasoning_coverage(&self) -> Option<bool> {
        self.server_reasoning_included
    }

    pub(crate) fn compact_token_usage_estimate(
        &self,
        retain_reasoning: bool,
    ) -> context_manager::TokenUsageEstimate {
        self.history.token_usage_estimate_for_model_input_with_coverage(
            self.server_reasoning_coverage(), retain_reasoning,
        )
    }

    /// The cache key for the current state, plus whether it matches the entry
    /// we already hold.
    ///
    /// `compact_ratio` is passed in because it lives on the session config that
    /// this module cannot read directly; it feeds `compact_trigger_tokens`, so a
    /// ratio-only config change must still invalidate the entry.
    pub(crate) fn context_usage_cache_key(
        &self,
        retain_reasoning: bool,
        compact_ratio: f64,
    ) -> ContextUsageCacheKey {
        ContextUsageCacheKey {
            usage_revision: self.history.usage_revision(),
            compact_window_start: self.compact_window_start,
            thread_skills: self.thread_skills.clone(),
            server_reasoning_included: self.server_reasoning_included,
            retain_reasoning,
            compact_ratio_bits: compact_ratio.to_bits(),
        }
    }

    #[cfg(test)]
    pub(crate) fn server_reasoning_included(&self) -> bool {
        self.server_reasoning_included.unwrap_or(false)
    }

    pub(crate) fn record_mcp_dependency_prompted<I>(&mut self, names: I)
    where
        I: IntoIterator<Item = String>,
    {
        self.mcp_dependency_prompted.extend(names);
    }

    pub(crate) fn mcp_dependency_prompted(&self) -> HashSet<String> {
        self.mcp_dependency_prompted.clone()
    }

    pub(crate) fn set_dependency_env(&mut self, values: HashMap<String, String>) {
        for (key, value) in values {
            self.dependency_env.insert(key, value);
        }
    }

    pub(crate) fn dependency_env(&self) -> HashMap<String, String> {
        self.dependency_env.clone()
    }

    pub(crate) fn set_session_startup_prewarm(
        &mut self,
        startup_prewarm: SessionStartupPrewarmHandle,
    ) {
        self.startup_prewarm = Some(startup_prewarm);
    }

    pub(crate) fn take_session_startup_prewarm(&mut self) -> Option<SessionStartupPrewarmHandle> {
        self.startup_prewarm.take()
    }

    /// Test-only: whether a prewarm handle is currently pending.
    #[cfg(test)]
    pub(crate) fn has_session_startup_prewarm(&self) -> bool {
        self.startup_prewarm.is_some()
    }

    /// Claim the one-time prewarm slot for this session.
    ///
    /// Returns `true` for the caller that wins the claim. Later turns get
    /// `false` and must not schedule another prewarm.
    pub(crate) fn claim_startup_prewarm_scheduled(&mut self) -> bool {
        if self.startup_prewarm_scheduled {
            return false;
        }
        self.startup_prewarm_scheduled = true;
        true
    }

    /// Whether the one-time prewarm claim has already been taken.
    pub(crate) fn has_startup_prewarm_claim(&self) -> bool {
        self.startup_prewarm_scheduled
    }
    // Adds connector IDs to the active set and returns the merged selection.
    pub(crate) fn merge_connector_selection<I>(&mut self, connector_ids: I) -> HashSet<String>
    where
        I: IntoIterator<Item = String>,
    {
        self.active_connector_selection.extend(connector_ids);
        self.active_connector_selection.clone()
    }

    // Returns the current connector selection tracked on session state.
    pub(crate) fn get_connector_selection(&self) -> HashSet<String> {
        self.active_connector_selection.clone()
    }

    // Removes all currently tracked connector selections.
    pub(crate) fn clear_connector_selection(&mut self) {
        self.active_connector_selection.clear();
    }

    pub(crate) fn thread_skills(&self) -> Vec<ThreadSkill> {
        self.thread_skills.clone()
    }

    pub(crate) fn set_thread_skills(&mut self, skills: Vec<ThreadSkill>) {
        self.thread_skills = skills;
    }

    pub(crate) fn set_pending_session_start_source(
        &mut self,
        value: Option<hooks_api::SessionStartSource>,
    ) {
        self.pending_session_start_source = value;
    }

    pub(crate) fn take_pending_session_start_source(
        &mut self,
    ) -> Option<hooks_api::SessionStartSource> {
        self.pending_session_start_source.take()
    }

    pub(crate) fn record_granted_permissions(&mut self, permissions: AdditionalPermissionProfile) {
        self.granted_permissions =
            merge_permission_profiles(self.granted_permissions.as_ref(), Some(&permissions));
    }

    pub(crate) fn granted_permissions(&self) -> Option<AdditionalPermissionProfile> {
        self.granted_permissions.clone()
    }
}

// Sometimes new snapshots don't include credits or plan information.
// Preserve those from the previous snapshot when missing. For `limit_id`, treat
// missing values as the default `"codex"` bucket.
fn merge_rate_limit_fields(
    previous: Option<&RateLimitSnapshot>,
    mut snapshot: RateLimitSnapshot,
) -> RateLimitSnapshot {
    if snapshot.limit_id.is_none() {
        snapshot.limit_id = Some("codex".to_string());
    }
    if snapshot.credits.is_none() {
        snapshot.credits = previous.and_then(|prior| prior.credits.clone());
    }
    if snapshot.plan_type.is_none() {
        snapshot.plan_type = previous.and_then(|prior| prior.plan_type);
    }
    snapshot
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;
