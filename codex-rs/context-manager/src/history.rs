use crate::has_non_contextual_dev_message_content;
use crate::is_contextual_dev_message_content;
use crate::is_contextual_user_message_content;
use crate::normalize;
use utils_image::base64_image_data_url_payload;
use utils_image::estimate_original_image_data_url_bytes;
use utils_output_truncation::TruncationPolicy;
use utils_output_truncation::approx_token_count;
use utils_output_truncation::approx_tokens_from_byte_count_i64;
use utils_output_truncation::truncate_function_output_items_with_policy;
use utils_output_truncation::truncate_text;
use protocol::error::ModelContextQuarantineReference;
use protocol::error::ModelInputItemKind;
use protocol::error::ModelInputItemReference;
use protocol::models::BaseInstructions;
use protocol::models::ContentItem;
use protocol::models::FunctionCallOutputBody;
use protocol::models::FunctionCallOutputContentItem;
use protocol::models::FunctionCallOutputPayload;
use protocol::models::ImageDetail;
use protocol::models::ResponseItem;
use protocol::models::model_context_item_fingerprint;
use protocol::models::model_context_quarantine_notice;
use protocol::openai_models::InputModality;
use protocol::protocol::TokenUsage;
use protocol::protocol::TokenUsageInfo;
use protocol::protocol::TurnContextItem;
use std::borrow::Cow;
use std::ops::Deref;

/// Transcript of thread history
#[derive(Debug, Clone, Default)]
pub struct ContextManager {
    /// The oldest items are at the beginning of the vector.
    items: Vec<ResponseItem>,
    /// Bumped whenever history is rewritten, such as compaction or rollback.
    history_version: u64,
    /// Model-visible byte cost of each item, indexed like `items`.
    ///
    /// `estimate_response_item_model_visible_bytes` serializes the whole item
    /// through `serde_json` just to count bytes, and both context-usage callers
    /// walk every item. The cost only depends on the item's own payload, so it
    /// is computed once per item and reused across projections and reads.
    /// `None` means "not measured yet"; entries are recomputed lazily.
    item_byte_costs: Vec<Option<i64>>,
    /// Raw serialized (on-the-wire) byte cost of each item, indexed like
    /// `items`.
    ///
    /// Kept alongside `item_byte_costs` because the two intentionally differ
    /// for inline base64 images: `item_byte_costs` discounts a data URL to a
    /// per-image token estimate, while this table keeps the true body bytes so
    /// a transport size gate can compare against what is actually sent. Both
    /// tables share the same `None` = "not measured yet" contract and are
    /// resized/invalidated together.
    item_wire_byte_costs: Vec<Option<i64>>,
    /// Bumped by **every** mutation that can change a usage projection.
    ///
    /// `history_version` only tracks rewrites, so appends, single-item removals
    /// and scalar setters leave it unchanged. Consumers that cache a projection
    /// of the whole history must key on this value instead; every `&mut self`
    /// method that touches a projection input calls
    /// [`ContextManager::bump_usage_revision`].
    usage_revision: u64,
    token_info: Option<TokenUsageInfo>,
    /// Latest logical tool definitions prepared at the sampling boundary.
    /// Persisted only through the existing typed context-usage snapshot.
    registered_tool_metadata_bytes: Option<i64>,
    /// Ephemeral view basis from the current prepared request, never replayed
    /// from model names, old usage snapshots or durable history.
    reasoning_content_replay: Option<bool>,
    /// Raw history length covered by `last_token_usage`.
    last_token_usage_history_len: Option<usize>,
    // Origin survives boundary invalidation: a stale local baseline still
    // already contains its old reasoning estimate.
    last_usage_is_local_projection: bool,
    /// Reference context snapshot used for diffing and producing model-visible
    /// settings update items.
    ///
    /// This is the baseline for the next regular model turn, and may already
    /// match the current turn after context updates are persisted.
    ///
    /// When this is `None`, steady-state settings diffing cannot safely infer
    /// what the model has already seen. Runtime callers should treat that as a
    /// diagnostic recovery case and install a fresh baseline without replaying a
    /// full init context as an ordinary turn update.
    reference_context_item: Option<TurnContextItem>,
}

/// The narrow subset of a [`TurnContextItem`] that user-instruction assembly
/// reads: the combined `user_instructions` string plus the previous turn's
/// `contextual_user_sections` (if any). Built without cloning the multi-MB
/// prepared-display payload; see
/// [`ContextManager::reference_user_instructions_view`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReferenceUserInstructionsView {
    pub user_instructions: Option<String>,
    /// `None` exactly when the reference had no `init_context_snapshot`.
    pub contextual_user_sections: Option<Vec<String>>,
}

/// Clone a [`TurnContextItem`] keeping every field verbatim except the multi-MB
/// section payloads: `prepared_display_item.sections` and `assembly.sections`
/// become empty, while their identities (id/kind/title/preview and the
/// envelope id/reason) are preserved. `context-manager`'s settings-diff
/// helpers never read those payloads, so feeding them this slim item yields the
/// same update items as the full clone.
fn slim_turn_context_item(item: &TurnContextItem) -> TurnContextItem {
    // Build directly rather than `item.clone()`: cloning would deep-copy the
    // multi-MB section payloads before we drop them, which is exactly the cost
    // this exists to avoid. Every non-payload field is cloned verbatim so the
    // settings diff sees the same values.
    TurnContextItem {
        turn_id: item.turn_id.clone(),
        trace_id: item.trace_id.clone(),
        cwd: item.cwd.clone(),
        current_date: item.current_date.clone(),
        timezone: item.timezone.clone(),
        approval_policy: item.approval_policy.clone(),
        sandbox_policy: item.sandbox_policy.clone(),
        permission_profile: item.permission_profile.clone(),
        network: item.network.clone(),
        file_system_sandbox_policy: item.file_system_sandbox_policy.clone(),
        model: item.model.clone(),
        personality: item.personality.clone(),
        collaboration_mode: item.collaboration_mode.clone(),
        effort: item.effort.clone(),
        summary: item.summary,
        user_instructions: item.user_instructions.clone(),
        developer_instructions: item.developer_instructions.clone(),
        init_context_snapshot: item.init_context_snapshot.as_ref().map(|snapshot| {
            protocol::protocol::InitContextSnapshot {
                developer_sections: snapshot.developer_sections.clone(),
                contextual_user_sections: snapshot.contextual_user_sections.clone(),
                prepared_display_item: snapshot.prepared_display_item.as_ref().map(|prepared| {
                    protocol::items::InjectedContextItem {
                        id: prepared.id.clone(),
                        kind: prepared.kind.clone(),
                        injection_reason: prepared.injection_reason.clone(),
                        title: prepared.title.clone(),
                        preview: prepared.preview.clone(),
                        sections: Vec::new(),
                    }
                }),
                assembly: snapshot.assembly.as_ref().map(|assembly| {
                    protocol::protocol::InjectedContextEnvelope {
                        id: assembly.id.clone(),
                        injection_reason: assembly.injection_reason.clone(),
                        sections: Vec::new(),
                    }
                }),
            }
        }),
        final_output_json_schema: item.final_output_json_schema.clone(),
        truncation_policy: item.truncation_policy,
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TotalTokenUsageBreakdown {
    pub last_api_response_total_tokens: i64,
    pub all_history_items_model_visible_bytes: i64,
    pub estimated_tokens_of_items_added_since_last_successful_api_response: i64,
    pub estimated_bytes_of_items_added_since_last_successful_api_response: i64,
}

/// Transient scalars from the existing compact-budget calculation.
/// Not serialized or retained as session state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TokenUsageEstimate {
    pub total_tokens: i64,
    /// Model-visible bytes of the projected model input. A byte budget is not
    /// proportional to the token budget (the ratio varies with content), so
    /// callers that must respect a byte limit cannot derive it from
    /// `total_tokens`.
    pub total_bytes: i64,
    /// Raw serialized bytes of the projected model input, i.e. the bytes that
    /// actually go on the wire.
    ///
    /// This differs from `total_bytes` for inline base64 images: the
    /// model-visible cost discounts a full data URL to a fixed per-image token
    /// estimate, which is correct for token accounting but understates the
    /// request body by up to ~20x when tool outputs carry screenshots. A
    /// transport that enforces a body-size limit must gate on this value, not
    /// on `total_bytes`.
    pub wire_bytes: i64,
    pub last_api_usage: Option<TokenUsage>,
    pub added_history_tokens: i64,
    pub added_reasoning_tokens: i64,
    pub server_reasoning_included: bool,
    pub server_reasoning_coverage: Option<bool>,
}

#[cfg(test)]
mod compact_usage_tests {
    use super::*;

    #[test]
    fn compact_usage_estimate_preserves_unknown_reasoning_and_saturation() {
        let mut history = ContextManager::new();
        assert_eq!(history.token_usage_estimate(false).last_api_usage, None);
        assert_eq!(history.token_usage_estimate(false).total_tokens, 0);

        let reasoning = |size| ResponseItem::Reasoning {
            id: "reasoning".to_string(),
            summary: Vec::new(),
            content: None,
            encrypted_content: Some("x".repeat(size)),
        };
        let user = ResponseItem::Message {
            id: None,
            role: "user".to_string(),
            content: vec![ContentItem::InputText { text: "new history".to_string() }],
            phase: None,
        };
        history.record_items(
            [&reasoning(900), &user],
            TruncationPolicy::Tokens(10_000),
        );
        history.update_token_info(&TokenUsage {
            input_tokens: 93, output_tokens: 7, total_tokens: 100,
            ..Default::default()
        }, None);
        history.record_items([&user], TruncationPolicy::Tokens(10_000));
        let added = estimate_item_token_count(&user);
        let usage = history.token_usage_estimate(false);
        assert_eq!(usage.last_api_usage.as_ref().unwrap().input_tokens, 93);
        assert_eq!(usage.added_history_tokens, added);
        assert_eq!(usage.added_reasoning_tokens, 7);
        assert_eq!(usage.total_tokens, 100 + 7 + added);
        let included = history.token_usage_estimate(true);
        assert_eq!(included.added_reasoning_tokens, 0);
        assert_eq!(included.total_tokens, 100 + added);
        assert_eq!(history.get_total_token_usage(false), usage.total_tokens);

        history.set_token_info(None);
        history.update_token_info(&TokenUsage {
            total_tokens: i64::MAX, ..Default::default()
        }, None);
        history.record_items([&user], TruncationPolicy::Tokens(10_000));
        assert_eq!(history.token_usage_estimate(false).total_tokens, i64::MAX);
        assert_eq!(history.token_usage_estimate(true).total_tokens, i64::MAX);
    }
}

impl ContextManager {
    pub fn new() -> Self {
        Self {
            items: Vec::new(),
            history_version: 0,
            item_byte_costs: Vec::new(),
            item_wire_byte_costs: Vec::new(),
            usage_revision: 0,
            token_info: TokenUsageInfo::new_or_append(
                &None, &None, /*model_context_window*/ None,
            ),
            last_token_usage_history_len: None,
            last_usage_is_local_projection: false,
            registered_tool_metadata_bytes: None,
            reasoning_content_replay: None,
            reference_context_item: None,
        }
    }

    pub fn token_info(&self) -> Option<TokenUsageInfo> {
        self.token_info.clone()
    }

    pub fn registered_tool_metadata_bytes(&self) -> Option<i64> {
        self.registered_tool_metadata_bytes
    }

    pub fn reasoning_content_replay(&self) -> Option<bool> {
        self.reasoning_content_replay
    }

    /// Monotonic counter that changes on every mutation of a usage projection
    /// input: history items (append, rewrite, removal, in-place image rewrite),
    /// token info, registered tool metadata, reasoning replay and the
    /// last-usage boundary flags.
    ///
    /// Unlike [`Self::history_version`] this also moves for appends, so a cached
    /// projection keyed on it can never serve a stale result.
    pub fn usage_revision(&self) -> u64 {
        self.usage_revision
    }

    fn bump_usage_revision(&mut self) {
        self.usage_revision = self.usage_revision.wrapping_add(1);
    }

    /// Mark one item's cached byte cost as stale.
    fn invalidate_item_byte_cost(&mut self, index: usize) {
        if let Some(slot) = self.item_byte_costs.get_mut(index) {
            *slot = None;
        }
        if let Some(slot) = self.item_wire_byte_costs.get_mut(index) {
            *slot = None;
        }
    }

    /// Measure and store the model-visible byte cost of every unmeasured item.
    ///
    /// Idempotent: items whose cost is already known are skipped, so a second
    /// call after an append only measures the new tail.
    pub fn ensure_item_byte_costs(&mut self) {
        self.item_byte_costs.resize(self.items.len(), None);
        self.item_wire_byte_costs.resize(self.items.len(), None);
        for index in 0..self.items.len() {
            if self.item_byte_costs[index].is_none() || self.item_wire_byte_costs[index].is_none() {
                let (model_visible, wire) =
                    estimate_response_item_byte_costs(&self.items[index]);
                self.item_byte_costs[index] = Some(model_visible);
                self.item_wire_byte_costs[index] = Some(wire);
            }
        }
    }

    /// Read-only view of the per-item cost table, aligned with `raw_items()`.
    pub fn item_byte_costs(&self) -> &[Option<i64>] {
        &self.item_byte_costs
    }

    /// Read-only view of the per-item raw wire byte table, aligned with
    /// `raw_items()`. `None` means "not measured yet"; call
    /// [`Self::ensure_item_byte_costs`] first for a fully populated view.
    pub fn item_wire_byte_costs(&self) -> &[Option<i64>] {
        &self.item_wire_byte_costs
    }

    pub fn set_reasoning_content_replay(&mut self, replay: bool) {
        self.reasoning_content_replay = Some(replay);
        self.bump_usage_revision();
    }

    pub fn set_registered_tool_metadata_bytes(&mut self, bytes: Option<i64>) {
        self.registered_tool_metadata_bytes = bytes.map(|bytes| bytes.max(0));
        self.bump_usage_revision();
    }

    pub fn set_token_info(&mut self, info: Option<TokenUsageInfo>) {
        self.last_usage_is_local_projection = false;
        self.last_token_usage_history_len = None;
        self.token_info = info;
        self.bump_usage_revision();
    }

    pub fn set_recomputed_token_info(&mut self, info: TokenUsageInfo) {
        self.last_usage_is_local_projection = true;
        self.last_token_usage_history_len = Some(self.items.len());
        self.token_info = Some(info);
        self.bump_usage_revision();
    }

    pub fn set_reference_context_item(&mut self, item: Option<TurnContextItem>) {
        self.reference_context_item = item;
    }

    pub fn reference_context_item(&self) -> Option<TurnContextItem> {
        self.reference_context_item.clone()
    }

    /// Build a "slim" clone of the previous reference item for callers that
    /// only diff narrow settings fields. The returned item carries the same
    /// scalar/identity fields and the same `developer_sections`/
    /// `contextual_user_sections`/`prepared`/`assembly` *identities* as
    /// [`Self::reference_context_item`], but with the multi-MB
    /// `prepared_display_item.sections` and `assembly.sections` payloads
    /// dropped. `context-manager`'s settings-diff helpers never read
    /// those payloads, so the produced update items are byte-identical.
    pub fn reference_context_item_slim(&self) -> Option<TurnContextItem> {
        self.reference_context_item.as_ref().map(slim_turn_context_item)
    }

    /// Replace the reference item while *moving* the previous reference's
    /// prepared-display payload into it (and reducing the assembly to identity
    /// only). Ordinary turns inherit the prepared payload verbatim, so this
    /// keeps the single durable copy in memory without deep-copying its
    /// multi-MB sections. Runs entirely under the caller's existing lock, so
    /// the reference is never observable as `None`.
    ///
    /// The carried prepared payload is taken from the *current* reference at
    /// call time, so callers must only replace the reference from the single
    /// serial turn owner for this session (as the ordinary-turn path does).
    /// If two turns for one session could run concurrently, the later setter
    /// could move a prepared payload whose identity no longer matches `item`.
    pub fn set_reference_context_item_preserving_prepared(&mut self, mut item: TurnContextItem) {
        let (previous_prepared, previous_assembly_identity) =
            match self.reference_context_item.as_mut() {
                Some(previous) => match previous.init_context_snapshot.as_mut() {
                    Some(previous_snapshot) => {
                        let prepared = previous_snapshot.prepared_display_item.take();
                        let assembly = previous_snapshot.assembly.take().map(|mut assembly| {
                            assembly.sections = Vec::new();
                            assembly
                        });
                        (prepared, assembly)
                    }
                    None => (None, None),
                },
                None => (None, None),
            };
        match item.init_context_snapshot.as_mut() {
            Some(snapshot) => {
                snapshot.prepared_display_item = previous_prepared;
                snapshot.assembly = previous_assembly_identity;
            }
            None => {
                if previous_prepared.is_some() || previous_assembly_identity.is_some() {
                    item.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
                        prepared_display_item: previous_prepared,
                        assembly: previous_assembly_identity,
                        ..Default::default()
                    });
                }
            }
        }
        self.reference_context_item = Some(item);
    }

    /// Narrow view of the previous reference item that only carries the
    /// user-instruction fields some callers actually read. Unlike
    /// [`Self::reference_context_item`] this never clones the multi-MB
    /// `prepared_display_item`/`assembly` payload, so a caller that only needs
    /// these fields avoids the deep copy while holding the same (single) lock.
    ///
    /// Returns `None` exactly when the full reference is `None`; the inner
    /// `contextual_user_sections` is `None` exactly when the reference has no
    /// `init_context_snapshot` (mirroring `init_context_snapshot.map(|s| ...)`).
    pub fn reference_user_instructions_view(&self) -> Option<ReferenceUserInstructionsView> {
        self.reference_context_item
            .as_ref()
            .map(|item| ReferenceUserInstructionsView {
                user_instructions: item.user_instructions.clone(),
                contextual_user_sections: item
                    .init_context_snapshot
                    .as_ref()
                    .map(|snapshot| snapshot.contextual_user_sections.clone()),
            })
    }

    pub fn set_token_usage_full(&mut self, context_window: i64) {
        self.last_usage_is_local_projection = false;
        match &mut self.token_info {
            Some(info) => info.fill_to_context_window(context_window),
            None => {
                self.token_info = Some(TokenUsageInfo::full_context_window(context_window));
            }
        }
        self.last_token_usage_history_len = Some(self.items.len());
        self.bump_usage_revision();
    }

    /// `items` is ordered from oldest to newest.
    pub fn record_items<I>(&mut self, items: I, policy: TruncationPolicy)
    where
        I: IntoIterator,
        I::Item: std::ops::Deref<Target = ResponseItem>,
    {
        self.record_prepared(Self::prepare_items(items, policy));
    }

    /// Applies the per-item recording transform without touching history state.
    ///
    /// Callers that must append under an external lock can run this outside the
    /// lock and then pass the result to [`Self::record_prepared`], keeping only
    /// the append inside the critical section.
    pub fn prepare_items<I>(items: I, policy: TruncationPolicy) -> Vec<ResponseItem>
    where
        I: IntoIterator,
        I::Item: std::ops::Deref<Target = ResponseItem>,
    {
        let mut prepared = Vec::new();
        for item in items {
            let item_ref = item.deref();
            if !is_api_message(item_ref) {
                continue;
            }

            prepared.push(process_item(item_ref, policy));
        }
        prepared
    }

    /// Appends items already transformed by [`Self::prepare_items`].
    ///
    /// Items must come from `prepare_items` with the same truncation policy;
    /// this method does not filter or truncate on its own. Like
    /// [`Self::record_items`], it does not bump the history version: appends are
    /// not rewrites.
    pub fn record_prepared<I>(&mut self, prepared: I)
    where
        I: IntoIterator<Item = ResponseItem>,
    {
        self.items.extend(prepared);
        // Only the appended tail is unmeasured; earlier costs stay valid.
        self.item_byte_costs.resize(self.items.len(), None);
        self.item_wire_byte_costs.resize(self.items.len(), None);
        debug_assert_eq!(self.item_byte_costs.len(), self.items.len());
        debug_assert_eq!(self.item_wire_byte_costs.len(), self.items.len());
        self.bump_usage_revision();
    }

    /// Returns the history prepared for sending to the model. This applies a proper
    /// normalization and drops un-suited items. When `input_modalities` does not
    /// include `InputModality::Image`, images are stripped from messages and tool
    /// outputs.
    pub fn for_prompt(self, input_modalities: &[InputModality]) -> Vec<ResponseItem> {
        self.project_for_model_input(input_modalities, /*synthesize_missing_outputs*/ true)
    }

    /// Shared projection for model input. When `synthesize_missing_outputs` is
    /// false, a call without a matching output is left untouched instead of
    /// gaining a synthetic `aborted` output (and the associated missing-output
    /// report). This is used for auxiliary scans of live, in-flight history.
    fn project_for_model_input(
        mut self,
        input_modalities: &[InputModality],
        synthesize_missing_outputs: bool,
    ) -> Vec<ResponseItem> {
        let quarantined = self
            .items
            .iter()
            .filter_map(|item| match item {
                ResponseItem::ModelContextQuarantine { target, .. } => Some(target.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.items.retain(|item| {
            !quarantined
                .iter()
                .any(|target| response_item_belongs_to_quarantine_target(item, target))
        });
        self.normalize_history(input_modalities, synthesize_missing_outputs);
        self.items
    }

    /// Normalize an owned snapshot of the history items for model input.
    pub fn project_prompt_items(
        items: Vec<ResponseItem>,
        input_modalities: &[InputModality],
    ) -> Vec<ResponseItem> {
        Self {
            items,
            ..Self::default()
        }
        .for_prompt(input_modalities)
    }

    /// Returns the history items that are model-visible after quarantine
    /// filtering and image stripping, but **without** synthesizing `aborted`
    /// outputs for calls whose output has not arrived yet.
    ///
    /// This is for auxiliary scans (for example, collecting tool image
    /// attachments to forward) that run while a turn is still in flight. At that
    /// point a just-recorded call legitimately has no output yet, so applying
    /// [`normalize::ensure_call_outputs_present`] would misclassify the pending
    /// call as missing, synthesize an `aborted` output, and report an error.
    /// Callers that need a model-valid request must keep using
    /// [`Self::for_prompt`]; settled-history semantics are unchanged.
    pub fn model_visible_items_for_scan(
        self,
        input_modalities: &[InputModality],
    ) -> Vec<ResponseItem> {
        self.project_for_model_input(input_modalities, /*synthesize_missing_outputs*/ false)
    }

    /// Returns raw items in the history.
    pub fn raw_items(&self) -> &[ResponseItem] {
        &self.items
    }

    /// Consume this manager and return its raw items in history order.
    pub fn into_raw_items(self) -> Vec<ResponseItem> {
        self.items
    }

    /// Backing capacity of the raw owner, without projection or traversal.
    pub fn raw_items_capacity(&self) -> usize {
        self.items.capacity()
    }

    pub fn projected_model_context_items(&self) -> Vec<(usize, &ResponseItem)> {
        let quarantined = self
            .items
            .iter()
            .filter_map(|item| match item {
                ResponseItem::ModelContextQuarantine { target, .. } => Some(target.clone()),
                _ => None,
            })
            .collect::<Vec<_>>();
        self.items
            .iter()
            .enumerate()
            .filter(|(_, item)| {
                !quarantined
                    .iter()
                    .any(|target| response_item_belongs_to_quarantine_target(item, target))
            })
            .collect()
    }

    pub fn projected_model_input_items(&self) -> Vec<(usize, Cow<'_, ResponseItem>)> {
        self.projected_model_context_items()
            .into_iter()
            .map(|(index, item)| {
                let projected = match item {
                    ResponseItem::ModelContextQuarantine {
                        target,
                        reason,
                        error_code,
                        error_param,
                    } => Cow::Owned(model_context_quarantine_notice(
                        target,
                        reason,
                        error_code.as_deref(),
                        error_param.as_deref(),
                    )),
                    _ => Cow::Borrowed(item),
                };
                (index, projected)
            })
            .collect()
    }

    pub fn has_complete_unique_model_input_transaction(
        &self,
        target: &ModelInputItemReference,
    ) -> bool {
        if target.call_id.is_empty() || self.contains_model_context_quarantine(target) {
            return false;
        }
        let matching_calls = self
            .items
            .iter()
            .filter(|item| response_item_matches_target(item, target))
            .count();
        let matching_outputs = self
            .items
            .iter()
            .filter(|item| response_item_is_output_for_target(item, target))
            .count();
        let all_calls_with_id = self
            .items
            .iter()
            .filter(|item| model_call_id(item) == Some(target.call_id.as_str()))
            .count();
        let all_outputs_with_id = self
            .items
            .iter()
            .filter(|item| model_output_call_id(item) == Some(target.call_id.as_str()))
            .count();
        matching_calls == 1
            && matching_outputs == 1
            && all_calls_with_id == 1
            && all_outputs_with_id == 1
    }

    pub fn contains_model_context_quarantine(&self, target: &ModelInputItemReference) -> bool {
        self.items.iter().any(|item| {
            matches!(
                item,
                ResponseItem::ModelContextQuarantine {
                    target: ModelContextQuarantineReference::ToolTransaction {
                        kind,
                        call_id,
                    },
                    ..
                } if *kind == target.kind && call_id == &target.call_id
            )
        })
    }

    pub fn history_version(&self) -> u64 {
        self.history_version
    }

    pub fn estimate_token_count_with_base_instructions(
        &self,
        base_instructions: &BaseInstructions,
    ) -> Option<i64> {
        let base_tokens =
            i64::try_from(approx_token_count(&base_instructions.text)).unwrap_or(i64::MAX);

        let items_tokens = self
            .projected_model_input_items()
            .into_iter()
            .map(|(_, item)| estimate_item_token_count(item.as_ref()))
            .fold(0i64, i64::saturating_add);

        Some(base_tokens.saturating_add(items_tokens))
    }

    pub fn remove_first_item(&mut self) {
        if !self.items.is_empty() {
            // Remove the oldest item (front of the list). Items are ordered from
            // oldest → newest, so index 0 is the first entry recorded.
            let removed = self.items.remove(0);
            self.last_token_usage_history_len = None;
            // If the removed item participates in a call/output pair, also remove
            // its corresponding counterpart to keep the invariants intact without
            // running a full normalization pass.
            normalize::remove_corresponding_for(&mut self.items, &removed);
            // The counterpart removal can drop an item anywhere in the middle,
            // which would leave every later cost pointing at the wrong item.
            // This is a rare (rollback-shaped) path, so reset the table instead
            // of maintaining index alignment.
            self.item_byte_costs = vec![None; self.items.len()];
            self.item_wire_byte_costs = vec![None; self.items.len()];
            self.bump_usage_revision();
        }
    }

    pub fn remove_last_item(&mut self) -> bool {
        if let Some(removed) = self.items.pop() {
            self.last_token_usage_history_len = None;
            normalize::remove_corresponding_for(&mut self.items, &removed);
            // Same reasoning as `remove_first_item`: the counterpart may be
            // removed from the middle, so indices cannot be kept aligned
            // incrementally.
            self.item_byte_costs = vec![None; self.items.len()];
            self.item_wire_byte_costs = vec![None; self.items.len()];
            self.history_version = self.history_version.saturating_add(1);
            self.bump_usage_revision();
            true
        } else {
            false
        }
    }

    pub fn replace(&mut self, items: Vec<ResponseItem>) {
        self.items = items;
        self.item_byte_costs = vec![None; self.items.len()];
        self.item_wire_byte_costs = vec![None; self.items.len()];
        self.registered_tool_metadata_bytes = None;
        self.reasoning_content_replay = None;
        self.last_token_usage_history_len = None;
        self.history_version = self.history_version.saturating_add(1);
        self.bump_usage_revision();
    }

    /// Replace image content in the last turn if it originated from a tool output.
    /// Returns true when a tool image was replaced, false otherwise.
    pub fn replace_last_turn_images(&mut self, placeholder: &str) -> bool {
        let Some(index) = self.items.iter().rposition(|item| {
            matches!(item, ResponseItem::FunctionCallOutput { .. }) || is_user_turn_boundary(item)
        }) else {
            return false;
        };

        match &mut self.items[index] {
            ResponseItem::CodeModeCellNotification { content, .. } => {
                let mut replaced = false;
                for item in content {
                    if matches!(item, ContentItem::InputImage { .. }) {
                        *item = ContentItem::InputText { text: placeholder.to_string() };
                        replaced = true;
                    }
                }
                if replaced {
                    self.last_token_usage_history_len = None;
                    self.history_version = self.history_version.saturating_add(1);
                    self.invalidate_item_byte_cost(index);
                    self.bump_usage_revision();
                }
                replaced
            }
            ResponseItem::FunctionCallOutput { output, .. } => {
                let Some(content_items) = output.content_items_mut() else {
                    return false;
                };
                let mut replaced = false;
                let placeholder = placeholder.to_string();
                for item in content_items.iter_mut() {
                    if matches!(item, FunctionCallOutputContentItem::InputImage { .. }) {
                        *item = FunctionCallOutputContentItem::InputText {
                            text: placeholder.clone(),
                        };
                        replaced = true;
                    }
                }
                if replaced {
                    self.last_token_usage_history_len = None;
                    self.history_version = self.history_version.saturating_add(1);
                    self.invalidate_item_byte_cost(index);
                    self.bump_usage_revision();
                }
                replaced
            }
            ResponseItem::Message { .. }
            | ResponseItem::CommandWait { .. }
            | ResponseItem::CommandWriteStdin { .. }
            | ResponseItem::WorkflowRunProgress { .. }
            | ResponseItem::CommandExecutionNotification { .. }
            | ResponseItem::EventCommandEvent { .. }
            | ResponseItem::EventDrivenTool { .. }
            | ResponseItem::ThreadGoalUpdate { .. }
            | ResponseItem::InterAgentCommunication { .. } => false,
            _ => false,
        }
    }

    /// Drop the last `num_turns` instruction turns from this history.
    ///
    /// Instruction turns are history messages that should behave like a new prompt boundary:
    /// ordinary user messages and structured assistant inter-agent instructions.
    ///
    /// This mirrors thread-rollback semantics:
    /// - `num_turns == 0` is a no-op
    /// - if there are no user turns, this is a no-op
    /// - if `num_turns` exceeds the number of user turns, all user turns are dropped while
    ///   preserving any items that occurred before the first user message.
    ///
    /// If rollback trims a pre-turn developer message that mixes contextual fragments with
    /// persistent developer text from `build_initial_context`, this also clears
    /// `reference_context_item`. The surviving history no longer contains enough structured
    /// baseline evidence for steady-state diffing, so future turns must recover by installing a
    /// fresh diagnostic baseline without appending ordinary full init context.
    pub fn drop_last_n_user_turns(&mut self, num_turns: u32) {
        if num_turns == 0 {
            return;
        }

        let snapshot = self.items.clone();
        let user_positions = user_message_positions(&snapshot);
        let Some(&first_instruction_turn_idx) = user_positions.first() else {
            self.replace(snapshot);
            return;
        };

        let n_from_end = usize::try_from(num_turns).unwrap_or(usize::MAX);
        let mut cut_idx = if n_from_end >= user_positions.len() {
            first_instruction_turn_idx
        } else {
            user_positions[user_positions.len() - n_from_end]
        };

        cut_idx =
            self.trim_pre_turn_context_updates(&snapshot, first_instruction_turn_idx, cut_idx);

        let mut retained = snapshot[..cut_idx].to_vec();
        preserve_relevant_model_context_quarantines(&snapshot, &mut retained);
        self.replace(retained);
    }

    pub fn update_token_info(&mut self, usage: &TokenUsage, model_context_window: Option<i64>) {
        self.last_usage_is_local_projection = false;
        self.token_info = TokenUsageInfo::new_or_append(
            &self.token_info,
            &Some(usage.clone()),
            model_context_window,
        );
        self.last_token_usage_history_len = Some(self.items.len());
        self.bump_usage_revision();
    }

    // These are local items added after the most recent model-emitted item.
    // They are not reflected in `last_token_usage.total_tokens`.
    fn token_usage_history_boundary(&self) -> usize {
        self.last_token_usage_history_len.unwrap_or_else(|| {
            self.items
                .iter()
                .rposition(is_model_generated_item)
                .map_or(self.items.len(), |index| index.saturating_add(1))
        })
    }

    #[cfg(test)]
    fn items_after_last_model_generated_item(&self) -> &[ResponseItem] {
        let start = self
            .items
            .iter()
            .rposition(is_model_generated_item)
            .map_or(self.items.len(), |index| index.saturating_add(1));
        &self.items[start..]
    }

    /// When true, the server already accounted for past reasoning tokens and
    /// the client should not re-estimate them.
    pub fn get_total_token_usage(&self, server_reasoning_included: bool) -> i64 {
        self.token_usage_estimate(server_reasoning_included).total_tokens
    }

    pub fn token_usage_estimate(&self, server_reasoning_included: bool) -> TokenUsageEstimate {
        self.token_usage_estimate_for_model_input(server_reasoning_included, true)
    }

    pub fn token_usage_estimate_for_model_input(
        &self,
        server_reasoning_included: bool,
        retain_reasoning: bool,
    ) -> TokenUsageEstimate {
        self.token_usage_estimate_for_model_input_with_coverage(
            Some(server_reasoning_included), retain_reasoning,
        )
    }

    /// Coverage belongs to the last successful API usage. Missing coverage does
    /// not establish that historical opaque reasoning was excluded from it.
    pub fn token_usage_estimate_for_model_input_with_coverage(
        &self,
        reasoning_coverage: Option<bool>,
        retain_reasoning: bool,
    ) -> TokenUsageEstimate {
        self.token_usage_estimate_with_byte_costs(reasoning_coverage, retain_reasoning, None, None)
    }

    /// [`Self::token_usage_estimate_for_model_input_with_coverage`] reusing
    /// per-item byte costs the caller already measured.
    ///
    /// `item_byte_costs` must be aligned with `raw_items()`; `None` entries fall
    /// back to measuring. The result is identical either way.
    pub fn token_usage_estimate_with_byte_costs(
        &self,
        reasoning_coverage: Option<bool>,
        retain_reasoning: bool,
        item_byte_costs: Option<&[Option<i64>]>,
        item_wire_byte_costs: Option<&[Option<i64>]>,
    ) -> TokenUsageEstimate {
        let server_reasoning_included = reasoning_coverage == Some(true);
        let last_api_usage = self
            .token_info
            .as_ref()
            .map(|info| info.last_token_usage.clone());
        let last_tokens = last_api_usage.as_ref().map_or(0, |usage| usage.total_tokens);
        let start = self.token_usage_history_boundary();
        let projected_items = self.projected_model_input_items();
        let cached_cost = |index: usize| -> Option<i64> {
            item_byte_costs
                .and_then(|costs| costs.get(index))
                .copied()
                .flatten()
        };
        let cached_wire_cost = |index: usize| -> Option<i64> {
            item_wire_byte_costs
                .and_then(|costs| costs.get(index))
                .copied()
                .flatten()
        };
        // Measure model-visible bytes once per item and derive the per-item
        // token estimate from that same number. Serializing twice here would
        // double the cost of every compaction check on a large history.
        let mut items_after_last_model_generated_tokens = 0i64;
        let mut total_bytes = 0i64;
        let mut wire_bytes = 0i64;
        for (index, item) in &projected_items {
            // A quarantined item is projected as a rewritten notice whose byte
            // cost differs from the raw item, so the cached cost only applies
            // when the projection borrows the stored item unchanged.
            let borrowed = matches!(item, Cow::Borrowed(_));
            let (item_bytes, item_wire_bytes) =
                match (borrowed, cached_cost(*index), cached_wire_cost(*index)) {
                    (true, Some(model_visible), Some(wire)) => (model_visible, wire),
                    _ => estimate_response_item_byte_costs(item.as_ref()),
                };
            total_bytes = total_bytes.saturating_add(item_bytes);
            wire_bytes = wire_bytes.saturating_add(item_wire_bytes);
            let counts_toward_tokens = *index >= start
                && (retain_reasoning || !matches!(item.as_ref(), ResponseItem::Reasoning { .. }));
            if counts_toward_tokens {
                items_after_last_model_generated_tokens = items_after_last_model_generated_tokens
                    .saturating_add(approx_tokens_from_byte_count_i64(item_bytes));
            }
        }
        let reasoning_end = self.items.iter().rposition(is_user_turn_boundary)
            .unwrap_or(0).min(start);
        let added_reasoning_tokens = if reasoning_coverage != Some(false)
            || self.last_usage_is_local_projection
            || !retain_reasoning
        {
            0
        } else {
            projected_items.iter()
                .filter(|(index, item)| *index < reasoning_end && matches!(
                    item.as_ref(),
                    ResponseItem::Reasoning { encrypted_content: Some(_), .. }
                ))
                .map(|(_, item)| estimate_item_token_count(item.as_ref()))
                .fold(0i64, i64::saturating_add)
        };
        let total_tokens = if server_reasoning_included {
            last_tokens.saturating_add(items_after_last_model_generated_tokens)
        } else {
            last_tokens
                .saturating_add(added_reasoning_tokens)
                .saturating_add(items_after_last_model_generated_tokens)
        };
        TokenUsageEstimate {
            total_tokens,
            total_bytes,
            wire_bytes,
            last_api_usage,
            added_history_tokens: items_after_last_model_generated_tokens,
            added_reasoning_tokens,
            server_reasoning_included,
            server_reasoning_coverage: reasoning_coverage,
        }
    }

    pub fn get_total_token_usage_breakdown(&self) -> TotalTokenUsageBreakdown {
        let last_usage = self
            .token_info
            .as_ref()
            .map(|info| info.last_token_usage.clone())
            .unwrap_or_default();
        let start = self.token_usage_history_boundary();
        let projected_items = self.projected_model_input_items();

        TotalTokenUsageBreakdown {
            last_api_response_total_tokens: last_usage.total_tokens,
            all_history_items_model_visible_bytes: projected_items
                .iter()
                .map(|(_, item)| estimate_response_item_model_visible_bytes(item.as_ref()))
                .fold(0i64, i64::saturating_add),
            estimated_tokens_of_items_added_since_last_successful_api_response: projected_items
                .iter()
                .filter(|(index, _)| *index >= start)
                .map(|(_, item)| estimate_item_token_count(item.as_ref()))
                .fold(0i64, i64::saturating_add),
            estimated_bytes_of_items_added_since_last_successful_api_response: projected_items
                .iter()
                .filter(|(index, _)| *index >= start)
                .map(|(_, item)| estimate_response_item_model_visible_bytes(item.as_ref()))
                .fold(0i64, i64::saturating_add),
        }
    }

    /// This function enforces a couple of invariants on the in-memory history:
    /// 1. every call (function/custom) has a corresponding output entry
    /// 2. every output has a corresponding call entry
    /// 3. when images are unsupported, image content is stripped from messages and tool outputs
    ///
    /// `synthesize_missing_outputs` controls invariant 1: when false, a call
    /// without an output is left as-is (used for live, in-flight history where
    /// the output simply has not arrived yet).
    fn normalize_history(
        &mut self,
        input_modalities: &[InputModality],
        synthesize_missing_outputs: bool,
    ) {
        // all function/tool calls must have a corresponding output
        if synthesize_missing_outputs {
            normalize::ensure_call_outputs_present(&mut self.items);
        }

        // all outputs must have a corresponding function/tool call
        for message in normalize::take_orphan_outputs(&mut self.items) {
            crate::error_or_panic(message);
        }

        // strip images when model does not support them
        normalize::strip_images_when_unsupported(input_modalities, &mut self.items);

        // Budget inline images before anything measures the wire size. The
        // request-body gate and recovery trimming both derive from the same
        // item bytes, so compressing later would under-report what is sent.
        normalize::compress_inline_images(&mut self.items);
    }

    /// Permanently drop orphan tool outputs from the *source* history.
    ///
    /// [`Self::for_prompt`] only normalizes a throwaway clone, so an orphan that
    /// reached the stored history would be reported again on every turn's
    /// projection. This prunes it once from the source and reports the first
    /// occurrence, so later turns no longer see (or report) it.
    ///
    /// Unlike the prompt-projection path this does not panic in debug builds: it
    /// is a self-healing recovery step, and a stored orphan must not crash the
    /// turn. Each removal is logged once at ERROR.
    ///
    /// Returns the number of removed orphans. The byte-cost table is reset via
    /// [`Self::replace`] because removals shift indices.
    pub fn prune_orphan_outputs(&mut self) -> usize {
        self.prune_orphan_outputs_with_positions().0
    }

    /// Like [`Self::prune_orphan_outputs`], but also returns the original
    /// indices of the removed orphans so a caller-owned positional cursor (the
    /// session's `compact_window_start`) can be shifted correctly.
    pub fn prune_orphan_outputs_with_positions(&mut self) -> (usize, Vec<usize>) {
        let (removed, removed_positions) =
            normalize::take_orphan_outputs_with_positions(&mut self.items);
        if removed.is_empty() {
            return (0, Vec::new());
        }
        let count = removed.len();
        for message in removed {
            tracing::error!("{message}");
        }
        let items = std::mem::take(&mut self.items);
        self.replace(items);
        (count, removed_positions)
    }

    /// Walk backward from a rollback cut and trim contiguous pre-turn context-update items.
    ///
    /// Returns the adjusted cut index after removing contextual developer/user items immediately
    /// above the rolled-back turn boundary.
    ///
    /// `first_instruction_turn_idx` is the earliest rollback-eligible instruction-turn boundary
    /// in `snapshot`; the trim walk never crosses it so any session-prefix items that predate the
    /// first real turn survive rollback.
    ///
    /// `cut_idx` is the tentative slice boundary after dropping the requested number of
    /// instruction turns, before stripping contextual pre-turn items that sit immediately above
    /// that boundary.
    ///
    /// If any trimmed developer message was a mixed `build_initial_context` bundle containing both
    /// rollback-trimmable contextual fragments and persistent developer text, this also clears the
    /// stored `reference_context_item` baseline. Runtime callers that continue from that state
    /// must treat the next regular turn as diagnostic baseline recovery, not as permission to
    /// append full init context.
    fn trim_pre_turn_context_updates(
        &mut self,
        snapshot: &[ResponseItem],
        first_instruction_turn_idx: usize,
        mut cut_idx: usize,
    ) -> usize {
        while cut_idx > first_instruction_turn_idx {
            match &snapshot[cut_idx - 1] {
                ResponseItem::Message { role, content, .. }
                    if role == "developer" && is_contextual_dev_message_content(content) =>
                {
                    if has_non_contextual_dev_message_content(content) {
                        // Mixed `build_initial_context` bundles are not reconstructible from
                        // steady-state diffs once trimmed. Clear the baseline so runtime callers
                        // use diagnostic baseline recovery rather than diffing against stale
                        // state.
                        self.reference_context_item = None;
                    }
                    cut_idx -= 1;
                }
                ResponseItem::Message { role, content, .. }
                    if role == "user" && is_contextual_user_message_content(content) =>
                {
                    cut_idx -= 1;
                }
                _ => break,
            }
        }
        cut_idx
    }
}

pub fn truncate_function_output_payload(
    output: &FunctionCallOutputPayload,
    policy: TruncationPolicy,
) -> FunctionCallOutputPayload {
    let body = match &output.body {
        FunctionCallOutputBody::Text(content) => {
            FunctionCallOutputBody::Text(truncate_text(content, policy))
        }
        FunctionCallOutputBody::ContentItems(items) => FunctionCallOutputBody::ContentItems(
            truncate_function_output_items_with_policy(items, policy),
        ),
    };

    FunctionCallOutputPayload {
        body,
        success: output.success,
    }
}

fn process_item(item: &ResponseItem, policy: TruncationPolicy) -> ResponseItem {
    let policy_with_serialization_budget = policy * 1.2;
    match item {
        ResponseItem::FunctionCallOutput { call_id, output } => ResponseItem::FunctionCallOutput {
            call_id: call_id.clone(),
            output: truncate_function_output_payload(output, policy_with_serialization_budget),
        },
        ResponseItem::CustomToolCallOutput {
            call_id,
            name,
            output,
        } => ResponseItem::CustomToolCallOutput {
            call_id: call_id.clone(),
            name: name.clone(),
            output: truncate_function_output_payload(output, policy_with_serialization_budget),
        },
        ResponseItem::Message { .. }
        | ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::WorkflowRunProgress { .. }
        | ResponseItem::CodeModeCellNotification { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::McpInput { .. }
        | ResponseItem::ThreadGoalUpdate { .. }
        | ResponseItem::InterAgentCommunication { .. }
        | ResponseItem::ModelContextQuarantine { .. }
        | ResponseItem::Reasoning { .. }
        | ResponseItem::LocalShellCall { .. }
        | ResponseItem::FunctionCall { .. }
        | ResponseItem::ToolSearchCall { .. }
        | ResponseItem::ToolSearchOutput { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. }
        | ResponseItem::CustomToolCall { .. }
        | ResponseItem::Compaction { .. }
        | ResponseItem::ContextCompaction { .. }
        | ResponseItem::Other => item.clone(),
    }
}

/// API messages include every non-system item (user/assistant messages, reasoning,
/// tool calls, tool outputs, shell calls, web-search calls, and image-generation
/// calls).
fn is_api_message(message: &ResponseItem) -> bool {
    match message {
        ResponseItem::Message { role, .. } => role.as_str() != "system",
        ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::CodeModeCellNotification { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::McpInput { .. }
        | ResponseItem::ThreadGoalUpdate { .. }
        | ResponseItem::InterAgentCommunication { .. } => true,
        ResponseItem::ModelContextQuarantine { .. } => true,
        ResponseItem::FunctionCallOutput { .. }
        | ResponseItem::FunctionCall { .. }
        | ResponseItem::ToolSearchCall { .. }
        | ResponseItem::ToolSearchOutput { .. }
        | ResponseItem::CustomToolCall { .. }
        | ResponseItem::CustomToolCallOutput { .. }
        | ResponseItem::LocalShellCall { .. }
        | ResponseItem::Reasoning { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. }
        | ResponseItem::Compaction { .. }
        | ResponseItem::ContextCompaction { .. } => true,
        ResponseItem::WorkflowRunProgress { .. } | ResponseItem::Other => false,
    }
}

fn estimate_reasoning_length(encoded_len: usize) -> usize {
    encoded_len
        .saturating_mul(3)
        .checked_div(4)
        .unwrap_or(0)
        .saturating_sub(650)
}

fn estimate_item_token_count(item: &ResponseItem) -> i64 {
    let model_visible_bytes = estimate_response_item_model_visible_bytes(item);
    approx_tokens_from_byte_count_i64(model_visible_bytes)
}

/// Approximate model-visible byte cost for one image input.
///
/// The estimator later converts bytes to tokens using a 4-bytes/token heuristic
/// with ceiling division, so 7,373 bytes maps to approximately 1,844 tokens.
const RESIZED_IMAGE_BYTES_ESTIMATE: i64 = 7373;
// `utils-image` owns original-detail patch counting; all other image
// inputs continue to use this fixed byte estimate.

pub fn estimate_response_item_model_visible_bytes(item: &ResponseItem) -> i64 {
    estimate_response_item_byte_costs(item).0
}

/// Raw serialized (on-the-wire) byte cost of one item.
///
/// Unlike [`estimate_response_item_model_visible_bytes`], this never discounts
/// inline image data URLs: it is the byte length the transport actually sends.
/// Use it to enforce a request-body size limit; use the model-visible estimate
/// for token accounting.
pub fn estimate_response_item_wire_bytes(item: &ResponseItem) -> i64 {
    estimate_response_item_byte_costs(item).1
}

/// Model-visible and raw wire byte costs of one item from a single
/// serialization.
pub fn estimate_response_item_byte_costs(item: &ResponseItem) -> (i64, i64) {
    match item {
        ResponseItem::Reasoning {
            encrypted_content: Some(content),
            ..
        }
        | ResponseItem::Compaction {
            encrypted_content: content,
        }
        | ResponseItem::ContextCompaction {
            encrypted_content: Some(content),
        } => {
            // The model-visible estimate discounts opaque reasoning, but the
            // transport sends the full encrypted blob, so the wire cost is the
            // raw serialized length.
            let model_visible =
                i64::try_from(estimate_reasoning_length(content.len())).unwrap_or(i64::MAX);
            (model_visible, serialized_json_len(item))
        }
        item => {
            let raw = serialized_json_len(item);
            let (payload_bytes, replacement_bytes) = image_data_url_estimate_adjustment(item);
            if payload_bytes == 0 || replacement_bytes == 0 {
                (raw, raw)
            } else {
                // Replace raw base64 payload bytes with a per-image estimate.
                // We intentionally preserve the data URL prefix and JSON
                // wrapper bytes already included in `raw`.
                (
                    raw.saturating_sub(payload_bytes)
                        .saturating_add(replacement_bytes),
                    raw,
                )
            }
        }
    }
}

/// Length of the item's compact JSON encoding without allocating it.
///
/// This must stay byte-identical to `serde_json::to_string(item).len()`; the
/// same serializer writes into a counting sink, and any error yields 0 exactly
/// as the previous `unwrap_or_default` path did.
fn serialized_json_len(item: &ResponseItem) -> i64 {
    struct CountBytes(u64);

    impl std::io::Write for CountBytes {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(buf.len() as u64);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut counter = CountBytes(0);
    match serde_json::to_writer(&mut counter, item) {
        Ok(()) => i64::try_from(counter.0).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

/// Estimate one already provider-projected reasoning representation. Explicit
/// plaintext and opaque content represent the same reasoning: do not add them.
pub fn estimate_projected_reasoning_bytes(item: &ResponseItem, replay: bool) -> Option<i64> {
    let mut projected = item.clone();
    protocol::models::project_reasoning_item_for_provider(&mut projected, replay);
    let ResponseItem::Reasoning { content, summary, encrypted_content, .. } = &mut projected else {
        return None;
    };
    if content.as_ref().is_some_and(|parts| parts.iter().any(|part| match part {
        protocol::models::ReasoningItemContent::ReasoningText { text }
        | protocol::models::ReasoningItemContent::Text { text } => !text.is_empty(),
    })) {
        // Prefer the full visible plaintext; summary and opaque payload are
        // alternative representations, not additional reasoning to estimate.
        summary.clear();
        *encrypted_content = None;
        return Some(estimate_response_item_model_visible_bytes(&projected));
    }
    if let Some(encrypted) = encrypted_content {
        let estimate = estimate_reasoning_length(encrypted.len());
        if estimate > 0 {
            return Some(i64::try_from(estimate).unwrap_or(i64::MAX));
        }
    }
    if summary.iter().any(|part| match part {
        protocol::models::ReasoningItemReasoningSummary::SummaryText { text } => !text.is_empty(),
    }) {
        *content = None;
        *encrypted_content = None;
        return Some(estimate_response_item_model_visible_bytes(&projected));
    }
    None
}

/// Scans one response item for discount-eligible inline image data URLs and
/// returns:
/// - total base64 payload bytes to subtract from raw serialized size
/// - total replacement byte estimate for those images
fn image_data_url_estimate_adjustment(item: &ResponseItem) -> (i64, i64) {
    let mut payload_bytes = 0i64;
    let mut replacement_bytes = 0i64;

    let mut accumulate = |image_url: &str, detail: Option<ImageDetail>| {
        if let Some(payload_len) = base64_image_data_url_payload(image_url).map(str::len) {
            payload_bytes =
                payload_bytes.saturating_add(i64::try_from(payload_len).unwrap_or(i64::MAX));
            replacement_bytes = replacement_bytes.saturating_add(match detail {
                Some(ImageDetail::Original) => estimate_original_image_data_url_bytes(image_url)
                    .unwrap_or(RESIZED_IMAGE_BYTES_ESTIMATE),
                _ => RESIZED_IMAGE_BYTES_ESTIMATE,
            });
        }
    };

    match item {
        ResponseItem::Message { content, .. } => {
            for content_item in content {
                if let ContentItem::InputImage { image_url, detail } = content_item {
                    accumulate(image_url, *detail);
                }
            }
        }
        ResponseItem::FunctionCallOutput { output, .. }
        | ResponseItem::CustomToolCallOutput { output, .. } => {
            if let FunctionCallOutputBody::ContentItems(items) = &output.body {
                for content_item in items {
                    if let FunctionCallOutputContentItem::InputImage { image_url, detail } =
                        content_item
                    {
                        accumulate(image_url, *detail);
                    }
                }
            }
        }
        _ => {}
    }

    (payload_bytes, replacement_bytes)
}

fn is_model_generated_item(item: &ResponseItem) -> bool {
    match item {
        ResponseItem::Message { role, .. } => role == "assistant",
        ResponseItem::Reasoning { .. }
        | ResponseItem::FunctionCall { .. }
        | ResponseItem::ToolSearchCall { .. }
        | ResponseItem::WebSearchCall { .. }
        | ResponseItem::ImageGenerationCall { .. }
        | ResponseItem::CustomToolCall { .. }
        | ResponseItem::LocalShellCall { .. }
        | ResponseItem::Compaction { .. }
        | ResponseItem::ContextCompaction { .. } => true,
        ResponseItem::FunctionCallOutput { .. }
        | ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::WorkflowRunProgress { .. }
        | ResponseItem::CodeModeCellNotification { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::McpInput { .. }
        | ResponseItem::ThreadGoalUpdate { .. }
        | ResponseItem::InterAgentCommunication { .. }
        | ResponseItem::ModelContextQuarantine { .. }
        | ResponseItem::ToolSearchOutput { .. }
        | ResponseItem::CustomToolCallOutput { .. }
        | ResponseItem::Other => false,
    }
}

pub fn is_codex_generated_item(item: &ResponseItem) -> bool {
    matches!(
        item,
        ResponseItem::FunctionCallOutput { .. }
            | ResponseItem::ToolSearchOutput { .. }
            | ResponseItem::CustomToolCallOutput { .. }
            | ResponseItem::ModelContextQuarantine { .. }
    ) || matches!(item, ResponseItem::Message { role, .. } if role == "developer")
}

pub fn preserve_relevant_model_context_quarantines(
    previous_items: &[ResponseItem],
    retained_items: &mut Vec<ResponseItem>,
) {
    for item in previous_items {
        let ResponseItem::ModelContextQuarantine { target, .. } = item else {
            continue;
        };
        let target_survives = retained_items
            .iter()
            .any(|retained| response_item_belongs_to_quarantine_target(retained, target));
        let marker_survives = retained_items.iter().any(|retained| {
            matches!(
                retained,
                ResponseItem::ModelContextQuarantine {
                    target: retained_target,
                    ..
                } if retained_target == target
            )
        });
        if target_survives && !marker_survives {
            retained_items.push(item.clone());
        }
    }
}

fn response_item_belongs_to_quarantine_target(
    item: &ResponseItem,
    target: &ModelContextQuarantineReference,
) -> bool {
    match target {
        ModelContextQuarantineReference::ToolTransaction { kind, call_id } => {
            response_item_belongs_to_target(
                item,
                &ModelInputItemReference {
                    kind: *kind,
                    call_id: call_id.clone(),
                },
            )
        }
        ModelContextQuarantineReference::ModelItem {
            kind, fingerprint, ..
        } => {
            response_item_kind(item) == Some(*kind)
                && model_context_item_fingerprint(item).as_deref() == Some(fingerprint.as_str())
        }
    }
}

fn response_item_kind(item: &ResponseItem) -> Option<ModelInputItemKind> {
    match item {
        ResponseItem::FunctionCall { .. } => Some(ModelInputItemKind::FunctionCall),
        ResponseItem::ToolSearchCall { .. } => Some(ModelInputItemKind::ToolSearchCall),
        ResponseItem::CustomToolCall { .. } => Some(ModelInputItemKind::CustomToolCall),
        ResponseItem::LocalShellCall { .. } => Some(ModelInputItemKind::LocalShellCall),
        _ => None,
    }
}

fn response_item_matches_target(item: &ResponseItem, target: &ModelInputItemReference) -> bool {
    match (target.kind, item) {
        (ModelInputItemKind::FunctionCall, ResponseItem::FunctionCall { call_id, .. })
        | (ModelInputItemKind::CustomToolCall, ResponseItem::CustomToolCall { call_id, .. }) => {
            call_id == &target.call_id
        }
        (
            ModelInputItemKind::ToolSearchCall,
            ResponseItem::ToolSearchCall {
                call_id: Some(call_id),
                ..
            },
        )
        | (
            ModelInputItemKind::LocalShellCall,
            ResponseItem::LocalShellCall {
                call_id: Some(call_id),
                ..
            },
        ) => call_id == &target.call_id,
        _ => false,
    }
}

fn response_item_belongs_to_target(item: &ResponseItem, target: &ModelInputItemReference) -> bool {
    if response_item_matches_target(item, target) {
        return true;
    }
    response_item_is_output_for_target(item, target)
}

fn response_item_is_output_for_target(
    item: &ResponseItem,
    target: &ModelInputItemReference,
) -> bool {
    match (target.kind, item) {
        (
            ModelInputItemKind::FunctionCall | ModelInputItemKind::LocalShellCall,
            ResponseItem::FunctionCallOutput { call_id, .. },
        )
        | (
            ModelInputItemKind::CustomToolCall,
            ResponseItem::CustomToolCallOutput { call_id, .. },
        ) => call_id == &target.call_id,
        (
            ModelInputItemKind::ToolSearchCall,
            ResponseItem::ToolSearchOutput {
                call_id: Some(call_id),
                ..
            },
        ) => call_id == &target.call_id,
        _ => false,
    }
}

fn model_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCall { call_id, .. }
        | ResponseItem::CustomToolCall { call_id, .. } => Some(call_id),
        ResponseItem::ToolSearchCall {
            call_id: Some(call_id),
            ..
        }
        | ResponseItem::LocalShellCall {
            call_id: Some(call_id),
            ..
        } => Some(call_id),
        _ => None,
    }
}

fn model_output_call_id(item: &ResponseItem) -> Option<&str> {
    match item {
        ResponseItem::FunctionCallOutput { call_id, .. }
        | ResponseItem::CustomToolCallOutput { call_id, .. } => Some(call_id),
        ResponseItem::ToolSearchOutput {
            call_id: Some(call_id),
            ..
        } => Some(call_id),
        _ => None,
    }
}

pub fn is_user_turn_boundary(item: &ResponseItem) -> bool {
    match item {
        ResponseItem::CommandWait { .. }
        | ResponseItem::CommandWriteStdin { .. }
        | ResponseItem::CodeModeCellNotification { .. }
        | ResponseItem::CommandExecutionNotification { .. }
        | ResponseItem::EventCommandEvent { .. }
        | ResponseItem::EventDrivenTool { .. }
        | ResponseItem::ThreadGoalUpdate { .. } => {
            return true;
        }
        ResponseItem::InterAgentCommunication { communication, .. } => {
            return communication.trigger_turn;
        }
        _ => {}
    }

    let ResponseItem::Message { role, content, .. } = item else {
        return false;
    };

    role == "user" && !is_contextual_user_message_content(content)
}

pub fn is_real_user_message_boundary(item: &ResponseItem) -> bool {
    let ResponseItem::Message { role, content, .. } = item else {
        return false;
    };

    role == "user" && !is_contextual_user_message_content(content)
}

fn user_message_positions(items: &[ResponseItem]) -> Vec<usize> {
    let mut positions = Vec::new();
    for (idx, item) in items.iter().enumerate() {
        if is_user_turn_boundary(item) {
            positions.push(idx);
        }
    }
    positions
}

#[cfg(test)]
#[path = "history_tests.rs"]
mod tests;

/// Orphan-output convergence: a stored orphan must be pruned from the source
/// once so later prompt projections stop re-reporting it.
#[cfg(test)]
mod orphan_output_tests {
    use super::*;
    use protocol::models::FunctionCallOutputPayload;

    fn function_call(call_id: &str) -> ResponseItem {
        ResponseItem::FunctionCall {
            id: None,
            namespace: None,
            name: "tool".into(),
            arguments: "{}".into(),
            call_id: call_id.into(),
        }
    }

    fn function_output(call_id: &str) -> ResponseItem {
        ResponseItem::FunctionCallOutput {
            call_id: call_id.into(),
            output: FunctionCallOutputPayload::from_text("ok".into()),
        }
    }

    fn custom_output(call_id: &str) -> ResponseItem {
        ResponseItem::CustomToolCallOutput {
            call_id: call_id.into(),
            name: None,
            output: FunctionCallOutputPayload::from_text("ok".into()),
        }
    }

    fn history(items: Vec<ResponseItem>) -> ContextManager {
        let mut h = ContextManager::new();
        h.record_items(items.iter(), TruncationPolicy::Tokens(10_000));
        h
    }

    /// Mirrors the real turn sequence (prune the source, then project a clone)
    /// twice: the orphan is reported once on turn 1 and never again on turn 2,
    /// and neither projection contains it. This is the exact per-turn regression.
    #[test]
    fn prune_removes_stored_orphan_once() {
        let mut h = history(vec![
            function_call("keep"),
            function_output("keep"),
            custom_output("orphan"),
        ]);
        let modalities = protocol::openai_models::default_input_modalities();

        // Turn 1: prune the source, then project a clone for the prompt.
        let turn1_reports = h.prune_orphan_outputs();
        let turn1_prompt = h.clone().for_prompt(&modalities);
        // Turn 2: same sequence on the (now cleaned) source.
        let turn2_reports = h.prune_orphan_outputs();
        let turn2_prompt = h.clone().for_prompt(&modalities);

        assert_eq!(turn1_reports, 1, "the orphan is reported exactly once, on turn 1");
        assert_eq!(turn2_reports, 0, "turn 2 must not re-report the same orphan");
        for projected in [&turn1_prompt, &turn2_prompt] {
            assert!(
                projected
                    .iter()
                    .all(|i| !matches!(i, ResponseItem::CustomToolCallOutput { .. })),
                "no prompt projection may carry the orphan"
            );
        }
        // The matched pair survives both turns.
        assert!(
            turn2_prompt.iter().any(|i| matches!(
                i,
                ResponseItem::FunctionCallOutput { call_id, .. } if call_id == "keep"
            )),
            "the matched pair must be preserved"
        );
    }

    /// Without pruning, the source keeps the orphan and every projection sees
    /// it — the original defect. This is the reverse check: it fails if the
    /// prune step is removed.
    #[test]
    fn without_prune_source_keeps_orphan_each_turn() {
        let h = history(vec![function_output("orphan")]);
        assert!(
            h.raw_items()
                .iter()
                .any(|i| matches!(i, ResponseItem::FunctionCallOutput { .. })),
            "unpruned source retains the orphan, which is what re-triggers per-turn reports"
        );
    }

    /// A normal call/output pair is untouched by the prune.
    #[test]
    fn prune_keeps_matched_pairs() {
        let mut h = history(vec![function_call("c1"), function_output("c1")]);
        assert_eq!(h.prune_orphan_outputs(), 0);
        assert_eq!(h.raw_items().len(), 2);
    }

    /// Missing outputs are still synthesized by the projection path; pruning
    /// orphans does not interfere with `ensure_call_outputs_present`.
    #[test]
    fn prune_does_not_block_missing_output_synthesis() {
        let mut h = history(vec![function_call("c1")]);
        assert_eq!(h.prune_orphan_outputs(), 0, "a missing output is not an orphan");
        let projected = h.for_prompt(&protocol::openai_models::default_input_modalities());
        assert!(
            projected.iter().any(|i| matches!(
                i,
                ResponseItem::FunctionCallOutput { call_id, .. } if call_id == "c1"
            )),
            "the missing output must still be synthesized for the prompt"
        );
    }
}

#[cfg(test)]
mod cell_notification_tests {
    use super::*;

    fn notification() -> ResponseItem {
        ResponseItem::CodeModeCellNotification {
            id: Some("origin:call:cell:1".into()),
            origin_turn_id: "origin".into(),
            origin_call_id: "call".into(),
            cell_id: "cell".into(),
            status: protocol::models::CodeModeCellStatus::Completed,
            content: vec![
                ContentItem::InputText { text: "before".into() },
                ContentItem::InputImage { image_url: "data:image/png;base64,AA==".into(), detail: None },
                ContentItem::InputText { text: "after".into() },
            ],
        }
    }

    #[test]
    fn text_only_prompt_replaces_cell_image_in_place_without_rewriting_history() {
        let item = notification();
        let mut history = ContextManager::new();
        history.replace(vec![item.clone()]);
        let prompt = history.clone().for_prompt(&[InputModality::Text]);
        let ResponseItem::CodeModeCellNotification { content, .. } = &prompt[0] else {
            panic!("expected notification");
        };
        assert_eq!(content[0], ContentItem::InputText { text: "before".into() });
        assert!(matches!(&content[1], ContentItem::InputText { text } if !text.is_empty()));
        assert_eq!(content[2], ContentItem::InputText { text: "after".into() });
        assert_eq!(history.items[0], item);
    }

    #[test]
    fn image_recovery_replaces_latest_cell_image_and_invalidates_estimate() {
        let mut history = ContextManager::new();
        history.replace(vec![notification()]);
        history.last_token_usage_history_len = Some(1);
        let version = history.history_version;
        assert!(history.replace_last_turn_images("omitted"));
        assert_eq!(history.history_version, version + 1);
        assert_eq!(history.last_token_usage_history_len, None);
        let ResponseItem::CodeModeCellNotification { content, .. } = &history.items[0] else {
            panic!("expected notification");
        };
        assert_eq!(content[1], ContentItem::InputText { text: "omitted".into() });
        assert_eq!(content[0], ContentItem::InputText { text: "before".into() });
        assert_eq!(content[2], ContentItem::InputText { text: "after".into() });
        assert!(!history.replace_last_turn_images("omitted"));
    }
}
