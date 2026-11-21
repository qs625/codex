use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use model_service_api::ModelRequestUsage;
use model_service_api::ModelUsageObservation;
use model_service_api::ModelUsageObserver;
use protocol::protocol::CacheUsageCheckpoint;
use protocol::protocol::CacheUsageResult;
use protocol::protocol::CacheUsageSnapshot;
use protocol::protocol::CacheUsageUnavailableReason;
use protocol::protocol::CacheUsageUnknownReason;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::ReportedCacheUsage;

#[derive(Default)]
struct Aggregate {
    reported: u64,
    ended: Option<u64>,
    input: u128,
    cached: u128,
    unknown: Option<CacheUsageUnknownReason>,
    invalid: bool,
    overflow: bool,
    // Older unknown checkpoints omitted their confirmed totals. Do not turn
    // later additions into a purported sum of all reported epoch requests.
    incomplete_reported_totals: bool,
    generation: model_service_api::ModelGenerationUsage,
    generation_unknown: bool,
}

impl Aggregate {
    fn empty() -> Self {
        Self { ended: Some(0), ..Self::default() }
    }

    fn merge(&mut self, usage: ModelRequestUsage) {
        self.generation.merge(&usage.generation);
        let reported = self.reported.checked_add(usage.reported_requests);
        if reported.is_none() {
            self.ended = None;
            self.unknown = Some(CacheUsageUnknownReason::UnclosedScope);
            self.incomplete_reported_totals = true;
        }
        self.ended = self.ended.zip(usage.ended_requests).and_then(|(a, b)| a.checked_add(b));
        if self.ended.is_none() {
            self.unknown.get_or_insert(CacheUsageUnknownReason::UnprovenTransport);
        }
        if usage.missing_usage {
            self.unknown.get_or_insert(CacheUsageUnknownReason::MissingUsage);
        }
        match (
            reported,
            self.input.checked_add(usage.input_tokens),
            self.cached.checked_add(usage.cached_input_tokens),
        ) {
            (Some(reported), Some(input), Some(cached)) => {
                self.reported = reported;
                self.input = input;
                self.cached = cached;
            }
            (Some(reported), _, _) => {
                self.reported = reported;
                self.overflow = true;
            }
            _ => {}
        }
        self.invalid |= usage.invalid_counts;
        self.overflow |= usage.overflow;
    }

    fn snapshot(&self, epoch_id: &str) -> CacheUsageSnapshot {
        let result = if self.overflow {
            CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::Overflow }
        } else if let Some(reason) = self.unknown.as_ref() {
            CacheUsageResult::Unknown { reason: reason.clone() }
        } else if self.invalid {
            CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::InvalidCounts }
        } else if self.ended == Some(0) {
            CacheUsageResult::Empty
        } else if self.input == 0 {
            CacheUsageResult::NotApplicable
        } else {
            CacheUsageResult::Known {
                input_tokens: self.input.to_string(),
                cached_input_tokens: self.cached.to_string(),
            }
        };
        CacheUsageSnapshot {
            epoch_id: epoch_id.to_string(),
            reported_requests: self.reported.to_string(),
            ended_requests: self.ended.map(|value| value.to_string()),
            reported_usage: (self.reported > 0
                && self.cached <= self.input && !self.overflow && !self.incomplete_reported_totals
                && !matches!(result, CacheUsageResult::Known { .. } | CacheUsageResult::NotApplicable)).then(|| ReportedCacheUsage {
                    input_tokens: self.input.to_string(),
                    cached_input_tokens: self.cached.to_string(),
                }),
            result,
            generation: (!self.generation_unknown || self.generation.completed_attempts > 0
                || self.generation.ttft_samples > 0 || self.generation.output_samples > 0
                || self.generation.generation_rate.completed_attempts > 0
                || self.generation.generation_rate.unavailable
                || self.generation.ttft_overflow || self.generation.output_overflow)
                .then(|| protocol::protocol::GenerationUsageSnapshot {
                generation_rate: Some(protocol::protocol::GenerationRateSnapshot {
                    completed_attempts: self.generation.generation_rate.completed_attempts.to_string(),
                    samples: self.generation.generation_rate.samples.to_string(),
                    output_tokens: self.generation.generation_rate.output_tokens.to_string(),
                    total_micros: self.generation.generation_rate.total_micros.to_string(),
                    unavailable: self.generation.generation_rate.unavailable,
                }),
                completed_attempts: self.generation.completed_attempts.to_string(),
                ttft_samples: self.generation.ttft_samples.to_string(),
                ttft_total_micros: self.generation.ttft_total_micros.to_string(),
                output_samples: self.generation.output_samples.to_string(),
                output_tokens: self.generation.output_tokens.to_string(),
                output_total_micros: self.generation.output_total_micros.to_string(),
                incomplete: self.generation.incomplete,
                unknown_history: self.generation_unknown,
                ttft_unavailable: self.generation.ttft_overflow,
                output_unavailable: self.generation.output_overflow,
                pending: false,
            }),
        }
    }
}

pub(crate) struct CacheTurnScope {
    pub(crate) epoch_id: String,
    pub(crate) turn_id: String,
    sealed: AtomicBool,
    active: AtomicUsize,
    pub(crate) pending_durable: AtomicBool,
}

pub(crate) struct CacheUsageState {
    epoch_id: String,
    aggregate: Aggregate,
    scope: Option<Arc<CacheTurnScope>>,
}

impl CacheUsageState {
    pub(crate) fn new(epoch_id: String) -> Self {
        Self { epoch_id, aggregate: Aggregate::empty(), scope: None }
    }

    pub(crate) fn from_rollout(epoch_id: String, items: &[RolloutItem]) -> Self {
        let snapshot = cache_usage_from_rollout(&epoch_id, items);
        let mut state = Self::new(snapshot.epoch_id.clone());
        state.restore_snapshot(snapshot);
        state
    }

    fn restore_snapshot(&mut self, snapshot: CacheUsageSnapshot) {
        let mut aggregate = Aggregate::empty();
        if let Some(generation) = snapshot.generation {
            if snapshot.epoch_id == self.epoch_id {
                aggregate.generation = self.aggregate.generation.clone();
            }
            aggregate.generation_unknown = generation.unknown_history
                || (snapshot.epoch_id == self.epoch_id && self.aggregate.generation_unknown);
            // Legacy checkpoints contain no total-generation samples. Never
            // reinterpret their output-phase durations under the new label.
            aggregate.generation.generation_rate = Default::default();
            if let Some(rate) = generation.generation_rate {
                let parsed = rate.completed_attempts.parse::<u64>().ok()
                    .zip(rate.samples.parse::<u64>().ok())
                    .zip(rate.output_tokens.parse::<u128>().ok())
                    .zip(rate.total_micros.parse::<u128>().ok())
                    .filter(|(((completed, samples), tokens), time)| {
                        samples <= completed
                            && ((*samples == 0 && *tokens == 0 && *time == 0)
                                || (*samples > 0 && *time > 0))
                    });
                if let Some((((completed_attempts, samples), output_tokens), total_micros)) = parsed {
                    aggregate.generation.generation_rate = model_service_api::ModelGenerationRateUsage {
                        completed_attempts, samples, output_tokens, total_micros,
                        unavailable: rate.unavailable,
                    };
                } else {
                    aggregate.generation.generation_rate.unavailable = true;
                }
            }
            if let Ok(completed) = generation.completed_attempts.parse::<u64>() {
                aggregate.generation.completed_attempts = completed;
                let ttft = generation.ttft_samples.parse::<u64>().ok()
                    .zip(generation.ttft_total_micros.parse::<u128>().ok())
                    .filter(|(samples, time)| *samples <= completed && (*samples > 0 || *time == 0));
                if let Some((samples, time)) = ttft {
                    aggregate.generation.ttft_samples = samples;
                    aggregate.generation.ttft_total_micros = time;
                } else { aggregate.generation.ttft_overflow = true; }
                let output = generation.output_samples.parse::<u64>().ok()
                    .zip(generation.output_tokens.parse::<u128>().ok())
                    .zip(generation.output_total_micros.parse::<u128>().ok())
                    .filter(|((samples, tokens), time)| {
                        *samples <= completed
                            && (generation.ttft_unavailable || aggregate.generation.ttft_overflow
                                || ttft.is_none_or(|(ttft, _)| *samples <= ttft))
                            && ((*samples == 0 && *tokens == 0 && *time == 0) || (*samples > 0 && *time > 0))
                    });
                if let Some(((samples, tokens), time)) = output {
                    aggregate.generation.output_samples = samples;
                    aggregate.generation.output_tokens = tokens;
                    aggregate.generation.output_total_micros = time;
                } else { aggregate.generation.output_overflow = true; }
            } else {
                aggregate.generation.ttft_overflow = true;
                aggregate.generation.output_overflow = true;
                aggregate.generation.incomplete = true;
                aggregate.generation_unknown = true;
            }
            aggregate.generation.incomplete |= generation.incomplete;
            aggregate.generation.ttft_overflow |= generation.ttft_unavailable;
            aggregate.generation.output_overflow |= generation.output_unavailable;
        } else {
            if snapshot.epoch_id == self.epoch_id {
                aggregate.generation = self.aggregate.generation.clone();
            }
            aggregate.generation_unknown = true;
        }
        let restore_reported = !matches!(snapshot.result,
            CacheUsageResult::Known { .. } | CacheUsageResult::NotApplicable);
        aggregate.incomplete_reported_totals = snapshot.reported_usage.is_none()
            && snapshot.reported_requests != "0"
            && !matches!(snapshot.result, CacheUsageResult::Known { .. } | CacheUsageResult::NotApplicable);
        let parsed = snapshot.reported_requests.parse::<u64>().ok().zip(
            snapshot.ended_requests.as_ref().map(|value| value.parse::<u64>().ok()).unwrap_or(Some(0)),
        );
        if let Some((reported, ended)) = parsed {
            aggregate.reported = reported;
            aggregate.ended = snapshot.ended_requests.as_ref().map(|_| ended);
        } else {
            aggregate.ended = None;
            aggregate.unknown = Some(CacheUsageUnknownReason::UnclosedScope);
        }
        match snapshot.result {
            CacheUsageResult::Empty if aggregate.reported == 0 && aggregate.ended == Some(0) => {}
            CacheUsageResult::Known { input_tokens, cached_input_tokens }
                if aggregate.ended == Some(aggregate.reported) && aggregate.reported > 0 => {
                match input_tokens.parse::<u128>().ok().zip(cached_input_tokens.parse::<u128>().ok()) {
                    Some((input, cached)) if input > 0 && cached <= input => {
                        aggregate.input = input;
                        aggregate.cached = cached;
                    }
                    _ => aggregate.unknown = Some(CacheUsageUnknownReason::UnclosedScope),
                }
            }
            CacheUsageResult::NotApplicable
                if aggregate.ended == Some(aggregate.reported) && aggregate.reported > 0 => {}
            CacheUsageResult::Unknown { reason } => aggregate.unknown = Some(reason),
            CacheUsageResult::Unavailable { reason } => match reason {
                CacheUsageUnavailableReason::InvalidCounts => aggregate.invalid = true,
                CacheUsageUnavailableReason::Overflow => aggregate.overflow = true,
            },
            _ => aggregate.unknown = Some(CacheUsageUnknownReason::UnclosedScope),
        }
        if aggregate.ended.is_none() {
            aggregate.unknown.get_or_insert(CacheUsageUnknownReason::UnprovenTransport);
        }
        if !aggregate.overflow
            && restore_reported
            && aggregate.reported > 0
            && let Some(reported) = snapshot.reported_usage
        {
            match reported.input_tokens.parse::<u128>().ok()
                .zip(reported.cached_input_tokens.parse::<u128>().ok())
            {
                Some((input, cached)) if cached <= input => {
                    aggregate.input = input;
                    aggregate.cached = cached;
                }
                _ => {
                    aggregate.input = 0;
                    aggregate.cached = 0;
                    aggregate.unknown = Some(CacheUsageUnknownReason::UnclosedScope);
                    aggregate.incomplete_reported_totals = true;
                }
            }
        }
        self.epoch_id = snapshot.epoch_id;
        self.aggregate = aggregate;
    }

    pub(crate) fn snapshot(&self) -> CacheUsageSnapshot {
        let mut snapshot = self.aggregate.snapshot(&self.epoch_id);
        if let Some(generation) = snapshot.generation.as_mut() {
            generation.pending = self.scope.as_ref().is_some_and(|scope| !scope.sealed.load(Ordering::SeqCst));
        }
        snapshot
    }

    pub(crate) fn mark_unknown(&mut self) {
        self.aggregate.unknown = Some(CacheUsageUnknownReason::UnclosedScope);
        self.aggregate.ended = None;
        self.aggregate.generation_unknown = true;
        self.aggregate.generation.incomplete = true;
    }

    pub(crate) fn pending(&mut self, turn_id: &str) -> Arc<CacheTurnScope> {
        if let Some(scope) = self.scope.as_ref()
            && scope.epoch_id == self.epoch_id
            && scope.turn_id == turn_id
            && !scope.sealed.load(Ordering::SeqCst)
        {
            return Arc::clone(scope);
        }
        if self.scope.as_ref().is_some_and(|scope| scope.active.load(Ordering::SeqCst) != 0) {
            self.mark_unknown();
        }
        let scope = Arc::new(CacheTurnScope {
            epoch_id: self.epoch_id.clone(),
            turn_id: turn_id.to_string(),
            sealed: AtomicBool::new(false),
            active: AtomicUsize::new(0),
            pending_durable: AtomicBool::new(false),
        });
        self.scope = Some(Arc::clone(&scope));
        scope
    }

    pub(crate) fn checkpoint(&self) -> CacheUsageCheckpoint {
        CacheUsageCheckpoint {
            snapshot: self.snapshot(),
            turn_id: self.scope.as_ref().map(|scope| scope.turn_id.clone()),
            settled: self.scope.as_ref().is_none_or(|scope| scope.sealed.load(Ordering::SeqCst)),
        }
    }

    pub(crate) fn seal(&mut self, turn_id: &str) -> Option<CacheUsageCheckpoint> {
        let scope = self.scope.as_ref()?;
        if scope.turn_id != turn_id {
            return None;
        }
        scope.sealed.store(true, Ordering::SeqCst);
        if scope.active.load(Ordering::SeqCst) != 0 {
            self.mark_unknown();
        }
        Some(self.checkpoint())
    }

    pub(crate) fn reset_candidate(epoch_id: String, turn_id: &str) -> Self {
        let mut state = Self::new(epoch_id);
        state.pending(turn_id);
        state
    }

    pub(crate) fn installed_reset(&mut self) {
        if let Some(scope) = self.scope.as_ref() {
            scope.pending_durable.store(true, Ordering::SeqCst);
        }
    }
}

pub(crate) struct CacheUsageGuard {
    owner: Arc<Mutex<CacheUsageState>>,
    scope: Arc<CacheTurnScope>,
    observation: Option<Box<dyn ModelUsageObservation>>,
}

impl CacheUsageGuard {
    pub(crate) fn new(
        owner: Arc<Mutex<CacheUsageState>>,
        scope: Arc<CacheTurnScope>,
        observation: Box<dyn ModelUsageObservation>,
    ) -> Self {
        // Caller holds the async admission ordering guard until this registration.
        scope.active.fetch_add(1, Ordering::SeqCst);
        Self { owner, scope, observation: Some(observation) }
    }

    pub(crate) fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>> {
        self.observation.as_ref().and_then(|observation| observation.observer())
    }

    pub(crate) fn finish(&mut self) -> bool {
        let Some(observation) = self.observation.take() else {
            return false;
        };
        let usage = observation.finish();
        let mut owner = self.owner.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        self.scope.active.fetch_sub(1, Ordering::SeqCst);
        if !owner.scope.as_ref().is_some_and(|scope| Arc::ptr_eq(scope, &self.scope))
            || self.scope.sealed.load(Ordering::SeqCst)
        {
            return false;
        }
        let before = owner.snapshot();
        owner.aggregate.merge(usage);
        owner.snapshot() != before
    }
}

impl Drop for CacheUsageGuard {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Reconstruct cache facts from exactly this prefix. A later live source
/// snapshot must never be substituted for a fork's earlier cut.
pub fn cache_usage_from_rollout(initial_epoch: &str, items: &[RolloutItem]) -> CacheUsageSnapshot {
    cache_usage_from_rollout_refs(initial_epoch, items.iter())
}

/// Borrowed variant for callers that only hold `Arc<RolloutItem>` pointers and
/// must not materialize an owned slice just to replay usage. Inputs made only
/// of `SessionMeta` records yield the same empty state as
/// [`cache_usage_from_rollout`].
pub(crate) fn cache_usage_from_rollout_refs<'a>(
    initial_epoch: &str,
    items: impl IntoIterator<Item = &'a RolloutItem>,
) -> CacheUsageSnapshot {
    let mut state = CacheUsageState::new(initial_epoch.to_string());
    let mut found = false;
    let mut gap = false;
    let mut compact_pending = false;
    let mut pre_compact_gap = false;
    let mut boundary_id: Option<String> = None;
    let mut sticky_issue: Option<CacheUsageResult> = None;
    let mut pending: Option<(String, String)> = None;
    let mut active = HashSet::new();
    let mut closed_turn: Option<String> = None;
    let mut saw_non_session_meta = false;
    for item in items {
        if !matches!(item, RolloutItem::SessionMeta(_)) {
            saw_non_session_meta = true;
        }
        match item {
            RolloutItem::Compacted(_) => {
                pre_compact_gap = gap;
                compact_pending = true;
                boundary_id = None;
                gap = true;
            }
            RolloutItem::EventMsg(EventMsg::ItemCompleted(event)) if compact_pending => {
                boundary_id = Some(event.item.id());
            }
            RolloutItem::EventMsg(EventMsg::TurnStarted(event)) => {
                if !active.is_empty() && !active.contains(&event.turn_id) {
                    gap = true;
                }
                active.insert(event.turn_id.clone());
                closed_turn = None;
            }
            RolloutItem::EventMsg(EventMsg::TurnComplete(event)) => {
                if closed_turn.as_deref() != Some(event.turn_id.as_str()) {
                    gap = true;
                }
                active.remove(&event.turn_id);
            }
            RolloutItem::EventMsg(EventMsg::TurnAborted(event)) => {
                if event.turn_id.as_deref() != closed_turn.as_deref() || event.turn_id.is_none() {
                    gap = true;
                }
                if let Some(id) = event.turn_id.as_ref() {
                    active.remove(id);
                }
            }
            RolloutItem::EventMsg(EventMsg::TokenCount(event)) => {
                let Some(checkpoint) = event.cache_usage.as_ref() else {
                    continue;
                };
                let reset = compact_pending
                    && boundary_id.as_deref() == Some(checkpoint.snapshot.epoch_id.as_str())
                    && checkpoint.snapshot.epoch_id != state.epoch_id
                    && checkpoint.snapshot.result == CacheUsageResult::Empty
                    && checkpoint.snapshot.reported_requests == "0"
                    && checkpoint.snapshot.ended_requests.as_deref() == Some("0");
                if reset {
                    gap = false;
                    compact_pending = false;
                    pending = None;
                    sticky_issue = None;
                } else if compact_pending
                    && boundary_id.as_deref() == Some(state.epoch_id.as_str())
                    && checkpoint.snapshot.epoch_id == state.epoch_id
                {
                    // Repeated delivery of the same committed boundary is not
                    // another reset and cannot erase later epoch observations.
                    compact_pending = false;
                    gap = pre_compact_gap;
                    continue;
                } else if found && checkpoint.snapshot.epoch_id != state.epoch_id {
                    gap = true;
                    continue;
                }
                found = true;
                let pair = checkpoint.turn_id.as_ref().map(|turn| (
                    checkpoint.snapshot.epoch_id.clone(), turn.clone(),
                ));
                if checkpoint.settled {
                    // A task that made no eligible model calls has no durable
                    // pending record. Its close may only repeat the preceding
                    // full snapshot; it cannot introduce any new usage.
                    let zero_addition = pending.is_none()
                        && checkpoint.snapshot == state.snapshot();
                    if pair.is_some() && pair != pending && !zero_addition {
                        gap = true;
                    }
                    pending = None;
                    closed_turn = checkpoint.turn_id.clone();
                } else {
                    if pending.is_some() && pair != pending {
                        gap = true;
                    }
                    pending = pair;
                    closed_turn = None;
                }
                let mut snapshot = checkpoint.snapshot.clone();
                if reset && snapshot.generation.as_ref().is_some_and(|generation| {
                    generation.completed_attempts != "0" || generation.ttft_samples != "0"
                        || generation.ttft_total_micros != "0" || generation.output_samples != "0"
                        || generation.output_tokens != "0" || generation.output_total_micros != "0"
                        || generation.generation_rate.as_ref().is_some_and(|rate|
                            rate.completed_attempts != "0" || rate.samples != "0"
                                || rate.output_tokens != "0" || rate.total_micros != "0"
                                || rate.unavailable)
                }) {
                    snapshot.generation = None;
                }
                match &snapshot.result {
                    CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::Overflow } => {
                        sticky_issue = Some(snapshot.result.clone());
                    }
                    CacheUsageResult::Unknown { .. }
                        if !matches!(sticky_issue, Some(CacheUsageResult::Unavailable {
                            reason: CacheUsageUnavailableReason::Overflow,
                        })) => sticky_issue = Some(snapshot.result.clone()),
                    CacheUsageResult::Unavailable { .. }
                        if !matches!(sticky_issue, Some(CacheUsageResult::Unknown { .. }
                            | CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::Overflow })) => {
                        sticky_issue = Some(snapshot.result.clone());
                    }
                    _ => {}
                }
                if let Some(issue) = sticky_issue.as_ref() {
                    snapshot.result = issue.clone();
                    if matches!(issue, CacheUsageResult::Unknown {
                        reason: CacheUsageUnknownReason::Legacy
                            | CacheUsageUnknownReason::UnprovenTransport
                            | CacheUsageUnknownReason::UnclosedScope,
                    }) {
                        snapshot.ended_requests = None;
                    }
                }
                state.restore_snapshot(snapshot);
                if gap {
                    state.mark_unknown();
                }
            }
            _ => {}
        }
    }
    if !saw_non_session_meta {
        return CacheUsageState::new(initial_epoch.to_string()).snapshot();
    }
    if !found {
        state.aggregate.unknown = Some(CacheUsageUnknownReason::Legacy);
        state.aggregate.ended = None;
        state.aggregate.generation_unknown = true;
    } else if gap || compact_pending || pending.is_some() || !active.is_empty() {
        state.mark_unknown();
    }
    state.snapshot()
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::protocol::SessionMeta;
    use protocol::protocol::SessionMetaLine;
    use protocol::protocol::TokenCountEvent;

    fn generation_usage() -> ModelRequestUsage {
        ModelRequestUsage {
            ended_requests: None,
            generation: model_service_api::ModelGenerationUsage {
                completed_attempts: 2, ttft_samples: 2, ttft_total_micros: 40_000,
                output_samples: 1, output_tokens: 10, output_total_micros: 100_000,
                incomplete: false, ttft_overflow: false, output_overflow: false,
                ..Default::default()
            },
            ..Default::default()
        }
    }

    #[test]
    fn generation_rate_legacy_restore_new_samples_restart_and_reset_are_separate() {
        let mut state = CacheUsageState::new("epoch".into());
        state.aggregate.merge(generation_usage());
        let mut legacy = state.snapshot();
        legacy.generation.as_mut().unwrap().generation_rate = None;
        let old_completed = legacy.generation.as_ref().unwrap().completed_attempts.clone();
        let mut restored = CacheUsageState::new("epoch".into());
        restored.restore_snapshot(legacy);
        assert_eq!(restored.snapshot().generation.as_ref().unwrap().completed_attempts, old_completed);
        assert_eq!(restored.aggregate.generation.generation_rate.samples, 0);
        restored.aggregate.generation.merge(&model_service_api::ModelGenerationUsage {
            generation_rate: model_service_api::ModelGenerationRateUsage {
                completed_attempts: 2, samples: 1, output_tokens: 349,
                total_micros: 2_000_000, unavailable: false,
            },
            ..Default::default()
        });
        let checkpoint = restored.snapshot();
        let encoded = serde_json::to_vec(&checkpoint).unwrap();
        let mut restarted = CacheUsageState::new("epoch".into());
        restarted.restore_snapshot(serde_json::from_slice(&encoded).unwrap());
        assert_eq!(restarted.snapshot().generation, checkpoint.generation);
        assert_eq!(restarted.aggregate.generation.generation_rate.output_tokens, 349);
        assert_eq!(CacheUsageState::new("new-compact".into()).aggregate.generation.generation_rate.samples, 0);
        let mut corrupt = restarted.snapshot();
        corrupt.generation.as_mut().unwrap().generation_rate.as_mut().unwrap().samples = "3".into();
        restarted.restore_snapshot(corrupt);
        assert!(restarted.aggregate.generation.generation_rate.unavailable);
    }

    #[test]
    fn generation_checkpoint_replay_fork_pending_and_epoch_reset_share_original_owner() {
        let mut state = CacheUsageState::new("epoch".into());
        let empty = state.snapshot();
        assert!(!empty.generation.as_ref().unwrap().unknown_history);
        assert_eq!(empty.generation.as_ref().unwrap().ttft_samples, "0");
        state.pending("turn");
        let pending = record(state.checkpoint());
        state.aggregate.merge(generation_usage());
        let settled = state.seal("turn").unwrap();
        let measured = settled.snapshot.generation.as_ref().unwrap();
        assert_eq!((&measured.ttft_samples, &measured.output_samples), (&"2".to_string(), &"1".to_string()));
        let wire = serde_json::to_string(&settled).unwrap();
        let items = [pending.clone(), record(serde_json::from_str(&wire).unwrap())];
        assert_eq!(cache_usage_from_rollout("epoch", &items).generation, settled.snapshot.generation);
        let fork_prefix = cache_usage_from_rollout("epoch", &[pending]);
        assert!(fork_prefix.generation.is_none(), "unclosed prefix has unknown timing, not a measured zero");
        state.pending("next");
        assert_eq!(state.snapshot().generation.as_ref().unwrap().ttft_samples, "2");
        assert!(state.snapshot().generation.as_ref().unwrap().pending);
        let reset = CacheUsageState::reset_candidate("new-epoch".into(), "next").snapshot();
        assert_eq!(reset.generation.as_ref().unwrap().ttft_samples, "0");
        assert!(!reset.generation.as_ref().unwrap().unknown_history);
        let legacy = cache_usage_from_rollout("legacy", &[RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            info: None, rate_limits: None, cache_usage: None,
        }))]);
        assert!(legacy.generation.is_none());
    }

    #[test]
    fn generation_late_old_scope_and_overflow_do_not_contaminate_new_epoch() {
        let owner = Arc::new(Mutex::new(CacheUsageState::new("old".into())));
        let scope = owner.lock().unwrap().pending("turn");
        let mut guard = CacheUsageGuard::new(owner.clone(), scope, Box::new(CompletedUsage(generation_usage())));
        *owner.lock().unwrap() = CacheUsageState::reset_candidate("new".into(), "turn");
        assert!(!guard.finish());
        assert_eq!(owner.lock().unwrap().snapshot().generation.unwrap().ttft_samples, "0");
        let mut state = CacheUsageState::new("epoch".into());
        state.aggregate.generation.ttft_total_micros = u128::MAX;
        state.aggregate.merge(generation_usage());
        assert!(state.snapshot().generation.unwrap().ttft_unavailable);
        assert!(!matches!(state.snapshot().result, CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::Overflow }));
    }

    #[test]
    fn generation_ttft_overflow_preserves_output_across_checkpoint_restore_and_replay() {
        let mut state = CacheUsageState::new("epoch".into());
        state.pending("turn");
        let pending = record(state.checkpoint());
        let sample = model_service_api::ModelGenerationUsage {
            completed_attempts: 1,
            ttft_samples: 1,
            ttft_total_micros: u128::MAX,
            output_samples: 1,
            output_tokens: 5,
            output_total_micros: 10,
            ..Default::default()
        };
        state.aggregate.generation.merge(&sample);
        state.aggregate.generation.merge(&model_service_api::ModelGenerationUsage {
            ttft_total_micros: 1,
            ..sample
        });
        let checkpoint = state.seal("turn").unwrap();
        let expected = checkpoint.snapshot.generation.clone().unwrap();
        assert!(expected.ttft_unavailable);
        assert!(!expected.output_unavailable);
        assert_eq!(expected.ttft_samples, "1");
        assert_eq!(expected.output_samples, "2");
        let mut restored = CacheUsageState::new("epoch".into());
        restored.restore_snapshot(checkpoint.snapshot.clone());
        assert_eq!(restored.snapshot().generation, Some(expected.clone()));
        assert_eq!(
            cache_usage_from_rollout("epoch", &[pending, record(checkpoint)]).generation,
            Some(expected),
        );
    }

    struct CompletedUsage(ModelRequestUsage);

    impl ModelUsageObservation for CompletedUsage {
        fn observer(&self) -> Option<Arc<dyn ModelUsageObserver>> {
            None
        }

        fn finish(self: Box<Self>) -> ModelRequestUsage {
            self.0
        }
    }

    fn complete_usage() -> Box<dyn ModelUsageObservation> {
        Box::new(CompletedUsage(ModelRequestUsage {
            reported_requests: 1,
            ended_requests: Some(1),
            input_tokens: 10,
            cached_input_tokens: 5,
            ..Default::default()
        }))
    }

    fn record(checkpoint: CacheUsageCheckpoint) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
            info: None,
            rate_limits: None,
            cache_usage: Some(checkpoint),
        }))
    }

    #[test]
    fn zero_call_close_preserves_empty_without_pending() {
        let mut state = CacheUsageState::new("epoch".into());
        state.pending("turn");
        let closed = state.seal("turn").unwrap();
        assert_eq!(
            cache_usage_from_rollout("epoch", &[record(closed.clone())]),
            closed.snapshot,
        );
    }

    #[test]
    fn metadata_only_new_thread_closes_reloads_and_accepts_first_clean_usage() {
        let metadata = RolloutItem::SessionMeta(protocol::protocol::SessionMetaLine {
            meta: protocol::protocol::SessionMeta::default(),
            git: None,
        });
        let mut items = vec![metadata];
        let mut state = CacheUsageState::from_rollout("epoch".into(), &items);
        assert_eq!(state.snapshot().result, CacheUsageResult::Empty);
        state.pending("zero");
        items.push(record(state.seal("zero").unwrap()));
        let mut state = CacheUsageState::from_rollout("epoch".into(), &items);
        assert_eq!(state.snapshot().result, CacheUsageResult::Empty);
        state.pending("first");
        items.push(record(state.checkpoint()));
        state.aggregate.merge(ModelRequestUsage {
            reported_requests: 1,
            ended_requests: Some(1),
            input_tokens: 100,
            cached_input_tokens: 50,
            ..Default::default()
        });
        items.push(record(state.seal("first").unwrap()));
        assert_eq!(
            cache_usage_from_rollout("epoch", &items).result,
            CacheUsageResult::Known {
                input_tokens: "100".into(),
                cached_input_tokens: "50".into(),
            },
        );
    }

    #[test]
    fn coverage_overflow_is_unknown_but_token_overflow_is_unavailable() {
        let report = ModelRequestUsage {
            reported_requests: 1,
            ended_requests: Some(1),
            input_tokens: 1,
            cached_input_tokens: 0,
            ..Default::default()
        };
        let mut coverage = Aggregate { reported: u64::MAX, ended: Some(u64::MAX),
            input: 100, cached: 50, ..Default::default() };
        coverage.merge(report.clone());
        assert_eq!(coverage.snapshot("epoch").ended_requests, None);
        assert!(matches!(coverage.snapshot("epoch").result, CacheUsageResult::Unknown { .. }));
        assert_eq!(coverage.snapshot("epoch").reported_usage, None);
        let mut tokens = Aggregate { input: u128::MAX, ..Aggregate::empty() };
        tokens.merge(report);
        assert_eq!(tokens.snapshot("epoch").ended_requests.as_deref(), Some("1"));
        assert_eq!(
            tokens.snapshot("epoch").result,
            CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::Overflow },
        );
    }

    #[test]
    fn abort_seals_active_scope_unknown_before_guard_drop() {
        let owner = Arc::new(Mutex::new(CacheUsageState::new("epoch".into())));
        let scope = owner.lock().unwrap().pending("turn");
        let mut guard = CacheUsageGuard::new(Arc::clone(&owner), scope, complete_usage());
        let sealed = owner.lock().unwrap().seal("turn").unwrap();
        assert!(sealed.settled);
        assert_eq!(sealed.snapshot.ended_requests, None);
        assert!(!guard.finish());
        assert_eq!(owner.lock().unwrap().snapshot(), sealed.snapshot);
    }

    #[test]
    fn reset_rejects_old_scope_contribution_even_when_turn_id_matches() {
        let owner = Arc::new(Mutex::new(CacheUsageState::new("old-epoch".into())));
        let scope = owner.lock().unwrap().pending("turn");
        let mut old = CacheUsageGuard::new(Arc::clone(&owner), scope, complete_usage());
        *owner.lock().unwrap() = CacheUsageState::reset_candidate("new-epoch".into(), "turn");
        assert!(!old.finish());
        let snapshot = owner.lock().unwrap().snapshot();
        assert_eq!(snapshot.epoch_id, "new-epoch");
        assert_eq!(snapshot.result, CacheUsageResult::Empty);
    }

    #[test]
    fn reopening_same_turn_does_not_accept_late_prior_scope() {
        let owner = Arc::new(Mutex::new(CacheUsageState::new("epoch".into())));
        let old_scope = owner.lock().unwrap().pending("turn");
        let mut old = CacheUsageGuard::new(Arc::clone(&owner), old_scope, complete_usage());
        owner.lock().unwrap().seal("turn");
        let next = owner.lock().unwrap().pending("turn");
        let before = owner.lock().unwrap().snapshot();
        assert!(!old.finish());
        assert_eq!(next.active.load(Ordering::SeqCst), 0);
        assert_eq!(owner.lock().unwrap().snapshot(), before);
    }

    #[test]
    fn zero_call_close_retains_known_unknown_and_unavailable() {
        for result in [
            CacheUsageResult::Known { input_tokens: "10".into(), cached_input_tokens: "0".into() },
            CacheUsageResult::Unknown { reason: CacheUsageUnknownReason::MissingUsage },
            CacheUsageResult::Unavailable { reason: CacheUsageUnavailableReason::InvalidCounts },
        ] {
            let mut state = CacheUsageState::new("epoch".into());
            let original = CacheUsageSnapshot {
                epoch_id: "epoch".into(),
                reported_requests: "1".into(),
                ended_requests: Some("1".into()),
                result,
                reported_usage: None,
                generation: None,
            };
            state.restore_snapshot(original);
            state.pending("turn");
            let mut before = state.snapshot();
            if let Some(generation) = before.generation.as_mut() { generation.pending = false; }
            assert_eq!(state.seal("turn").unwrap().snapshot, before);
        }
    }

    #[test]
    fn new_usage_without_pending_is_not_a_closed_proof() {
        let checkpoint = CacheUsageCheckpoint {
            snapshot: CacheUsageSnapshot {
                epoch_id: "epoch".into(),
                reported_requests: "1".into(),
                ended_requests: Some("1".into()),
                reported_usage: None,
                generation: None,
                result: CacheUsageResult::Known {
                    input_tokens: "9007199254740993".into(),
                    cached_input_tokens: "9007199254740992".into(),
                },
            },
            turn_id: Some("turn".into()),
            settled: true,
        };
        let snapshot = cache_usage_from_rollout("epoch", &[record(checkpoint)]);
        assert_eq!(snapshot.ended_requests, None);
        assert_eq!(
            snapshot.result,
            CacheUsageResult::Unknown { reason: CacheUsageUnknownReason::UnclosedScope },
        );
    }

    #[test]
    fn borrowed_scan_matches_expected_session_meta_and_token_states() {
        let meta = RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta::default(),
            git: None,
        });
        let mut state = CacheUsageState::new("epoch".into());
        state.pending("turn");
        let pending = record(state.checkpoint());
        state.aggregate.merge(ModelRequestUsage {
            reported_requests: 1,
            ended_requests: Some(1),
            input_tokens: 10,
            cached_input_tokens: 5,
            ..ModelRequestUsage::default()
        });
        let closed = record(state.seal("turn").unwrap());

        // Metadata-only prefixes take the empty shortcut. Compare against the
        // borrowed scan for parity, but also pin the exact shape so the test
        // cannot pass merely because both sides share an implementation.
        for items in [
            vec![],
            vec![meta.clone()],
            vec![meta.clone(), meta.clone()],
        ] {
            let owned = cache_usage_from_rollout("epoch", &items);
            let shared: Vec<Arc<RolloutItem>> = items.iter().cloned().map(Arc::new).collect();
            let borrowed = cache_usage_from_rollout_refs(
                "epoch",
                shared.iter().map(Arc::as_ref),
            );
            assert_eq!(borrowed, owned, "items: {items:?}");
            assert_eq!(borrowed.result, CacheUsageResult::Empty);
            assert_eq!(borrowed.ended_requests.as_deref(), Some("0"));
            assert!(borrowed.generation.is_some());
        }

        // Prefixes with real records must not take the empty shortcut.
        for items in [
            vec![meta.clone(), pending.clone()],
            vec![meta.clone(), pending.clone(), closed.clone()],
            vec![pending.clone()],
        ] {
            let owned = cache_usage_from_rollout("epoch", &items);
            let shared: Vec<Arc<RolloutItem>> = items.iter().cloned().map(Arc::new).collect();
            let borrowed = cache_usage_from_rollout_refs(
                "epoch",
                shared.iter().map(Arc::as_ref),
            );
            assert_eq!(borrowed, owned, "items: {items:?}");
            assert_ne!(borrowed.result, CacheUsageResult::Empty);
        }

        // A `TokenCount` without a cache checkpoint is still non-metadata
        // input. Pin the exact legacy shape independently of the shared
        // implementation: taking the empty shortcut here would yield `Empty`
        // with `ended_requests = Some("0")` and `Some` generation instead.
        let token_count_only = [RolloutItem::EventMsg(EventMsg::TokenCount(
            TokenCountEvent {
                info: None,
                rate_limits: None,
                cache_usage: None,
            },
        ))];
        let borrowed = cache_usage_from_rollout_refs("epoch", token_count_only.iter());
        assert_eq!(
            borrowed.result,
            CacheUsageResult::Unknown {
                reason: CacheUsageUnknownReason::Legacy,
            },
        );
        assert_eq!(borrowed.ended_requests, None);
        assert!(borrowed.generation.is_none());
        let shared: Vec<Arc<RolloutItem>> =
            token_count_only.iter().cloned().map(Arc::new).collect();
        assert_eq!(
            cache_usage_from_rollout_refs("epoch", shared.iter().map(Arc::as_ref)),
            borrowed,
        );
    }

    #[test]
    fn pending_prefix_is_unknown_and_settled_prefix_preserves_decimal_counts() {
        let mut state = CacheUsageState::new("epoch".into());
        state.pending("turn");
        let pending = record(state.checkpoint());
        state.aggregate.merge(ModelRequestUsage {
            reported_requests: 1,
            ended_requests: Some(1),
            input_tokens: 9007199254740993,
            cached_input_tokens: 9007199254740992,
            ..ModelRequestUsage::default()
        });
        let closed = state.seal("turn").unwrap();
        assert_eq!(
            cache_usage_from_rollout("epoch", &[pending.clone()]).ended_requests,
            None,
        );
        assert_eq!(
            cache_usage_from_rollout("epoch", &[pending, record(closed.clone())]),
            closed.snapshot,
        );
    }

    #[test]
    fn reported_pairs_survive_unknown_coverage_pending_replay_and_reset() {
        for (ended, missing, invalid, cached) in [
            (None, false, false, 25),
            (Some(2), true, false, 25),
            (Some(2), false, true, 25),
            (None, true, true, 0),
        ] {
            let mut state = CacheUsageState::new("epoch".into());
            state.pending("first");
            let pending = record(state.checkpoint());
            state.aggregate.merge(ModelRequestUsage {
                reported_requests: 1, ended_requests: ended,
                input_tokens: 100, cached_input_tokens: cached,
                missing_usage: missing, invalid_counts: invalid, overflow: false, ..Default::default()
            });
            let closed = state.seal("first").unwrap();
            let expected = closed.snapshot.clone();
            assert_eq!(expected.reported_usage, Some(ReportedCacheUsage {
                input_tokens: "100".into(), cached_input_tokens: cached.to_string(),
            }));
            let wire = serde_json::to_string(&closed).unwrap();
            let decoded: CacheUsageCheckpoint = serde_json::from_str(&wire).unwrap();
            let items = [pending, record(decoded)];
            assert_eq!(cache_usage_from_rollout("epoch", &items), expected);
            let mut cold = CacheUsageState::from_rollout("epoch".into(), &items);
            cold.pending("second");
            let mut pending_expected = expected.clone();
            pending_expected.generation.as_mut().unwrap().pending = true;
            assert_eq!(cold.snapshot(), pending_expected);
            // A pending durable replacement retains the confirmed subset too.
            let mut extended = items.to_vec();
            extended.push(record(cold.checkpoint()));
            assert_eq!(cache_usage_from_rollout("epoch", &extended).reported_usage, expected.reported_usage);
            cold.aggregate.merge(ModelRequestUsage {
                reported_requests: 1, ended_requests: Some(1),
                input_tokens: 100, cached_input_tokens: 50, ..Default::default()
            });
            assert_eq!(cold.snapshot().reported_usage, Some(ReportedCacheUsage {
                input_tokens: "200".into(), cached_input_tokens: (cached + 50).to_string(),
            }));
            assert_eq!(CacheUsageState::reset_candidate("new".into(), "second").snapshot().reported_usage, None);
        }
    }

    #[test]
    fn no_positive_pairs_or_overflow_never_project_reported_ratio() {
        for usage in [
            ModelRequestUsage { missing_usage: true, ended_requests: Some(1), ..Default::default() },
            ModelRequestUsage { invalid_counts: true, ended_requests: Some(1), ..Default::default() },
            ModelRequestUsage { reported_requests: 1, ended_requests: Some(1), ..Default::default() },
            ModelRequestUsage { reported_requests: 1, ended_requests: None, input_tokens: 100,
                cached_input_tokens: 50, overflow: true, ..Default::default() },
        ] {
            let mut state = CacheUsageState::new("epoch".into());
            state.aggregate.merge(usage);
            assert_eq!(state.snapshot().reported_usage, None);
            let mut cold = CacheUsageState::new("epoch".into());
            cold.restore_snapshot(state.snapshot());
            assert_eq!(cold.snapshot().reported_usage, None);
        }
        let legacy: CacheUsageSnapshot = serde_json::from_str(
            r#"{"epochId":"old","reportedRequests":"1","endedRequests":null,"result":{"status":"unknown","reason":"unproven_transport"}}"#,
        ).unwrap();
        let mut state = CacheUsageState::new("old".into());
        state.restore_snapshot(legacy);
        assert_eq!(state.snapshot().reported_usage, None);
        state.aggregate.merge(ModelRequestUsage {
            reported_requests: 1, ended_requests: None, input_tokens: 100,
            cached_input_tokens: 50, ..Default::default()
        });
        assert_eq!(state.snapshot().reported_usage, None);
    }

    #[test]
    fn optional_counts_never_override_overall_known_or_zero_input_authority() {
        for result in [
            CacheUsageResult::Known { input_tokens: "10".into(), cached_input_tokens: "0".into() },
            CacheUsageResult::NotApplicable,
        ] {
            let mut state = CacheUsageState::new("epoch".into());
            state.restore_snapshot(CacheUsageSnapshot {
                epoch_id: "epoch".into(), reported_requests: "1".into(), ended_requests: Some("1".into()),
                result: result.clone(),
                reported_usage: Some(ReportedCacheUsage { input_tokens: "100".into(), cached_input_tokens: "50".into() }),
                generation: None,
            });
            assert_eq!(state.snapshot(), CacheUsageSnapshot {
                epoch_id: "epoch".into(), reported_requests: "1".into(), ended_requests: Some("1".into()),
                result, reported_usage: None,
                generation: None,
            });
        }
    }

    #[test]
    fn http_zero_pairs_preserve_warm_cold_full_snapshots_before_later_positive_input() {
        let mut warm = CacheUsageState::new("epoch".into());
        warm.pending("first");
        let initial = record(warm.checkpoint());
        warm.aggregate.merge(ModelRequestUsage {
            reported_requests: 1, ended_requests: None, ..Default::default()
        });
        let closed = warm.seal("first").unwrap();
        assert_eq!(closed.snapshot.reported_usage, Some(ReportedCacheUsage {
            input_tokens: "0".into(), cached_input_tokens: "0".into(),
        }));
        let wire = serde_json::to_string(&closed).unwrap();
        let mut cold = CacheUsageState::from_rollout("epoch".into(), &[
            initial, record(serde_json::from_str(&wire).unwrap()),
        ]);
        assert_eq!(warm.snapshot(), cold.snapshot());
        for state in [&mut warm, &mut cold] {
            state.pending("second");
            state.aggregate.merge(ModelRequestUsage {
                reported_requests: 1, ended_requests: None, input_tokens: 100,
                cached_input_tokens: 50, ..Default::default()
            });
            state.seal("second");
        }
        assert_eq!(warm.snapshot(), cold.snapshot());
        assert_eq!(cold.snapshot().reported_usage, Some(ReportedCacheUsage {
            input_tokens: "100".into(), cached_input_tokens: "50".into(),
        }));
    }

    #[test]
    fn overflow_remains_sticky_across_checkpoints_and_clears_only_on_reset() {
        let mut state = CacheUsageState::new("epoch".into());
        state.pending("first");
        let pending = record(state.checkpoint());
        state.aggregate.merge(ModelRequestUsage {
            reported_requests: 1, ended_requests: None, input_tokens: 100,
            cached_input_tokens: 50, missing_usage: true, overflow: true, ..Default::default()
        });
        let overflow = state.seal("first").unwrap();
        let mut later = overflow.clone();
        later.snapshot.result = CacheUsageResult::Unknown { reason: CacheUsageUnknownReason::UnprovenTransport };
        later.snapshot.reported_usage = Some(ReportedCacheUsage { input_tokens: "100".into(), cached_input_tokens: "50".into() });
        let replay = cache_usage_from_rollout("epoch", &[pending, record(overflow.clone()), record(later)]);
        let mut expected = overflow.snapshot;
        // The second settled fact lacks a pending admission; generation coverage
        // is unknown, while the original cache overflow remains sticky.
        expected.generation = None;
        assert_eq!(replay, expected);
        assert_eq!(CacheUsageState::reset_candidate("next".into(), "second").snapshot().result, CacheUsageResult::Empty);
    }
}
