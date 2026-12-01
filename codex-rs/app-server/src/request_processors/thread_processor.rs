use super::*;
use crate::error_code::method_not_found;
use protocol::models::BUILT_IN_PERMISSION_PROFILE_DANGER_FULL_ACCESS;
use protocol::models::BUILT_IN_PERMISSION_PROFILE_WORKSPACE;
use protocol::protocol::EventMsg;
#[cfg(test)]
use std::path::PathBuf;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadElicitationRuntime;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadListenerRuntime;
use thread_service_api::LiveThreadSkillWatchRuntime;
use thread_service_api::LiveThreadTurnRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::PersistedThreadMetadataRuntime;

mod listing;
mod mcp_image_payload;
mod ops;
mod restart_history_cache;
mod runtime;
mod start;
mod support;
mod thread_read_activity_projection;
mod thread_turns_projection;
pub(crate) mod turn_projection_cache;

pub(crate) use self::listing::project_thread_from_runtime_snapshots;
use self::listing::ThreadListTimings;
#[cfg(test)]
pub(crate) use self::listing::runtime_restart_history;
pub(super) use self::ops::external_thread_startup_config;
pub(super) use self::ops::unsupported_external_root_active_op;
pub(crate) use self::runtime::thread_processor_new_thread;
use self::runtime::*;
pub(crate) use self::support::apply_stored_agent_metadata_to_loaded_thread;
pub(super) use self::support::apply_thread_stats_from_rollout_items;
pub(crate) use self::support::build_thread_from_snapshot;
pub(super) use self::support::cold_thread_lifecycle_status;
pub(crate) use self::support::stored_thread_root_agent_metadata_with_persisted;
pub(crate) use self::support::stored_thread_session_source_with_agent_metadata;
pub(crate) use self::support::thread_from_stored_thread;
pub(crate) use self::support::thread_store_resume_read_error;
use self::support::*;
pub(crate) use self::thread_read_activity_projection::build_display_turns_from_rollout_items;
pub(crate) use self::thread_read_activity_projection::build_display_turns_from_rollout_items_for_thread;
pub(crate) use self::thread_read_activity_projection::place_compaction_initialization_after_summary;
pub(crate) use self::thread_read_activity_projection::populate_projected_display_turns_from_rollout_items;
// Only the projection's own tests still use the bundled helper; the cold
// turn/start path times its three steps separately.
#[cfg(test)]
pub(crate) use self::thread_read_activity_projection::restore_persisted_display_turns_from_rollout_items;
pub(crate) use self::thread_read_activity_projection::compact_native_turn_resume_display_input;
pub(crate) use self::thread_read_activity_projection::prepare_persisted_display_projection_owned;
pub(crate) use self::thread_read_activity_projection::thread_id_for_display_projection;
use self::thread_read_activity_projection::*;
use self::thread_turns_projection::*;

const THREAD_LIST_DEFAULT_LIMIT: usize = 25;
const THREAD_LIST_MAX_LIMIT: usize = 100;

/// `(builds, hits)` the process-wide turn projection cache recorded for one
/// thread. Test-only: lets a real `thread/read` test prove the handler reaches
/// the cache instead of only exercising the projection helper.
#[cfg(test)]
pub(crate) fn turn_projection_cache_test_counts(thread_id: protocol::ThreadId) -> (u64, u64) {
    self::turn_projection_cache::shared().test_counts(thread_id)
}

/// Request-local measurements only; all history and restore decisions remain
/// with the existing read owner.
#[derive(Default)]
struct ThreadReadTimings {
    /// Single predicate for this request: read once from the shared
    /// cheap performance-timings gate. Every `resume_full_*` bucket below is derived from
    /// it, so a normal install reads no clock for them.
    trace_enabled: bool,
    projected_resume_applied: bool,
    auto_resume: Option<std::time::Duration>,
    /// Time spent waiting to acquire the per-thread `resume_lock` before the
    /// native resume body runs. `auto_resume` includes this wait; this lap
    /// attributes it separately so lock contention is visible.
    resume_lock_wait: Option<std::time::Duration>,
    /// `ensure_native_thread_loaded_for_read` body time (excludes lock wait).
    resume_body: Option<std::time::Duration>,
    listener: Option<std::time::Duration>,
    view: Option<std::time::Duration>,
    /// Sub-laps of `view` for the cold (persisted) `thread/read` path. Each is
    /// `None` unless tracing is enabled, so no clock is read on a normal
    /// install, and stays `None` on the live path where the step does not run.
    view_store_read: Option<std::time::Duration>,
    view_thread_from_stored: Option<std::time::Duration>,
    view_subscriptions: Option<std::time::Duration>,
    view_recover_compaction: Option<std::time::Duration>,
    view_populate_turns: Option<std::time::Duration>,
    /// Sub-laps of `view_populate_turns`.
    view_projection: Option<std::time::Duration>,
    view_build_turns: Option<std::time::Duration>,
    view_merge_tools: Option<std::time::Duration>,
    view_runtime_activity: Option<std::time::Duration>,
    view_prune: Option<std::time::Duration>,
    view_place_init: Option<std::time::Duration>,
    view_restore_facts: Option<std::time::Duration>,
    /// Tail steps that run on both the live and persisted paths.
    view_lifecycle_overlay: Option<std::time::Duration>,
    /// Sub-laps of `view_lifecycle_overlay`, filled in
    /// `live_thread_lifecycle_overlay`. Each is `None` unless tracing is enabled,
    /// so a normal install reads no clock for them. They tile the overlay
    /// function body: the first five bracket the individual awaits and
    /// `overlay_set_status` brackets the final `set_thread_status_and_interrupt_stale_turns`
    /// call, so their sum is at or below `view_lifecycle_overlay` (which also
    /// includes the cold short-circuit and the call overhead). On the cold
    /// short-circuit only `is_loaded` and `set_status` are set; the other four
    /// stay `None` because their awaits are skipped.
    view_overlay_is_loaded: Option<std::time::Duration>,
    view_overlay_agent_status: Option<std::time::Duration>,
    view_overlay_runtime_status: Option<std::time::Duration>,
    view_overlay_watch_status: Option<std::time::Duration>,
    view_overlay_active_turn: Option<std::time::Duration>,
    view_overlay_set_status: Option<std::time::Duration>,
    view_reconcile_commands: Option<std::time::Duration>,
    /// Sub-laps of `view` for the live runtime-projection path
    /// (`project_runtime_thread_for_read`). Each is `None` unless tracing is
    /// enabled, and stays `None` on the cold persisted path where the step does
    /// not run.
    view_live_display_snapshot: Option<std::time::Duration>,
    view_legacy_upgrade_probe: Option<std::time::Duration>,
    /// Only set when the legacy-upgrade probe hits and materialization runs;
    /// `None` on the common no-upgrade path.
    view_materialize_items: Option<std::time::Duration>,
    view_project_snapshots: Option<std::time::Duration>,
    view_effective_init_context: Option<std::time::Duration>,
    /// Sub-laps of `view_project_snapshots` (the live runtime-projection
    /// builder). `Some` only while tracing is on and the live path runs, so a
    /// normal install reads no clock for them.
    view_proj_build_thread: Option<std::time::Duration>,
    view_proj_presentation: Option<std::time::Duration>,
    view_proj_stats: Option<std::time::Duration>,
    view_proj_subscriptions: Option<std::time::Duration>,
    view_proj_turns: Option<std::time::Duration>,
    view_proj_active_commands: Option<std::time::Duration>,
    /// The cached-turn steps that are *not* the projection itself: the
    /// `include_turns` deep copy (right after the lookup, before active-command
    /// projection) and clearing the turn list (at the very end, when turns are
    /// not returned).
    view_proj_turns_copy: Option<std::time::Duration>,
    view_proj_turns_clear: Option<std::time::Duration>,
    /// Whether the cached turn projection was served from the
    /// `turn_projection_cache` (true) or rebuilt (false). `Some` only on the
    /// revision-cached `thread/read` path while tracing is on; the uncached
    /// callers leave it `None`.
    view_proj_turns_cache_hit: Option<bool>,
    persisted_history: Option<std::time::Duration>,
    /// Sub-laps of `auto_resume`, filled in by
    /// `repair_or_restore_persisted_native_thread`. All `None` unless tracing is
    /// enabled, so the clock is never read on a normal install.
    resume_state_db_get: Option<std::time::Duration>,
    resume_subscriptions: Option<std::time::Duration>,
    resume_config_load: Option<std::time::Duration>,
    resume_apply_live: Option<std::time::Duration>,
    resume_persist_reconciled: Option<std::time::Duration>,
    /// Projected-path only: the `read_loaded_resume_thread` disk read (its own
    /// `resume_projected_read_phases` event breaks it down further).
    resume_projected_read: Option<std::time::Duration>,
    /// Projected-path only: the first `is_live_thread_loaded` probe plus
    /// `live_thread_config_refresh_snapshot` (live session layers used to
    /// reconcile the run config).
    resume_live_config_refresh: Option<std::time::Duration>,
    /// Projected-path only: the second `is_live_thread_loaded` probe plus owner
    /// revalidation around the apply step (the first probe is part of
    /// `resume_live_config_refresh`). `None` if that probe declines or the read
    /// falls back to the full path.
    resume_owner_recheck: Option<std::time::Duration>,
    /// Buckets for the cold (non-projected) full-resume path only. `None`
    /// whenever the read took the projected path or tracing is off.
    resume_full_store_read: Option<std::time::Duration>,
    resume_full_state_db: Option<std::time::Duration>,
    resume_full_subscriptions: Option<std::time::Duration>,
    resume_full_config_load: Option<std::time::Duration>,
    resume_full_restore: Option<std::time::Duration>,
    resume_full_snapshot: Option<std::time::Duration>,
    resume_full_build_thread: Option<std::time::Duration>,
    /// Sub-laps of `resume_full_restore`, filled by the thread service through
    /// `RestoreTimings`. All `None` unless tracing is on. They are nested inside
    /// `resume_full_restore`, not carved out of it, and are not disjoint from
    /// each other's parents (`spawn_thread` contains the session build).
    /// When the pre-claim probe short-circuits to an already-live thread,
    /// `resume_restore_preamble` (measured in the wrapper, before the probe) and
    /// `resume_restore_probe` are set; the rest stay `None`.
    resume_restore_preamble: Option<std::time::Duration>,
    resume_restore_probe: Option<std::time::Duration>,
    resume_restore_prepare: Option<std::time::Duration>,
    resume_restore_agent_path: Option<std::time::Duration>,
    resume_restore_spawn_thread: Option<std::time::Duration>,
    /// Sub-laps of `resume_restore_spawn_thread`, filled by the thread service.
    /// `None` unless the performance-timings gate is on; they tile the wrapper around
    /// `Codex::spawn`, whose inner event is `session_spawn_phases`.
    resume_restore_spawn_thread_permit: Option<std::time::Duration>,
    resume_restore_spawn_thread_live: Option<std::time::Duration>,
    resume_restore_spawn_thread_env: Option<std::time::Duration>,
    resume_restore_spawn_thread_codex_spawn: Option<std::time::Duration>,
    resume_restore_spawn_thread_finalize: Option<std::time::Duration>,
    resume_restore_spawn_thread_lifecycle: Option<std::time::Duration>,
    /// Shared with the `session_spawn_phases` event for the same spawn.
    resume_restore_spawn_id: Option<String>,
    resume_restore_persist_metadata: Option<std::time::Duration>,
    /// Whether the thread was already live when the full resume began. Lets
    /// post-restart first reads be separated from in-process later reads.
    resume_full_live_before: Option<bool>,
}

impl ThreadReadTimings {
    /// Drop the projected-path sub-laps.
    ///
    /// A projected attempt can fail after it has already timed some of its
    /// steps; the same `timings` is then reused by the cold full path. Without
    /// this, the full-resume event would carry those stale projected numbers
    /// alongside its own buckets, which would misattribute latency.
    fn discard_projected_buckets(&mut self) {
        self.resume_state_db_get = None;
        self.resume_subscriptions = None;
        self.resume_config_load = None;
        self.resume_apply_live = None;
        self.resume_persist_reconciled = None;
        self.resume_projected_read = None;
        self.resume_live_config_refresh = None;
        self.resume_owner_recheck = None;
    }

    /// `auto_resume` is the parent lap of `resume_lock_wait` + `resume_body`.
    /// Guard the decomposition so a future move of the `phase_started` marker
    /// or the body timer is caught instead of silently double-counting.
    fn assert_auto_resume_decomposition(&self) {
        if let (Some(total), Some(wait), Some(body)) =
            (self.auto_resume, self.resume_lock_wait, self.resume_body)
        {
            debug_assert!(
                wait + body <= total,
                "resume_lock_wait ({wait:?}) + resume_body ({body:?}) exceeds auto_resume ({total:?})"
            );
        }
    }

    /// The `view_proj_*` inner laps decompose `view_project_snapshots`. Guard
    /// that the timed segments sum to no more than the parent lap, so a lap
    /// whose `elapsed()` is taken too late (turning it into "start to function
    /// end") is caught here instead of masquerading as a hotspot.
    ///
    /// Limitation: this catches a late `elapsed()` on an *early* segment, whose
    /// cumulative value inflates the sum past the parent. A late `elapsed()` on
    /// the *last* segment sums to roughly the parent and only trips this guard
    /// when the lateness exceeds timer noise. The live trace test additionally
    /// asserts `view_proj_turns_copy < view_project_snapshots`, which pins the
    /// copy window's upper bound structurally. Note this is a `debug_assert!`,
    /// so it is inert in release builds.
    fn assert_projection_decomposition(&self) {
        let Some(parent) = self.view_project_snapshots else {
            return;
        };
        let segments = [
            self.view_proj_build_thread,
            self.view_proj_presentation,
            self.view_proj_stats,
            self.view_proj_subscriptions,
            self.view_proj_turns,
            self.view_proj_active_commands,
            self.view_proj_turns_copy,
            self.view_proj_turns_clear,
        ];
        let mut sum = std::time::Duration::ZERO;
        for segment in segments.into_iter().flatten() {
            sum += segment;
        }
        debug_assert!(
            sum <= parent,
            "view_proj_* inner laps sum to {sum:?}, exceeding view_project_snapshots {parent:?}"
        );
    }

    /// The `resume_restore_spawn_thread_*` laps tile `resume_restore_spawn_thread`:
    /// they are the wrapper work around `Codex::spawn` (whose inner cost is the
    /// `session_spawn_phases` event). Guard that they never sum past the parent,
    /// which catches a lap whose `elapsed()` is taken too late. `debug_assert!`,
    /// so inert in release builds.
    fn assert_spawn_thread_decomposition(&self) {
        let Some(parent) = self.resume_restore_spawn_thread else {
            return;
        };
        let segments = [
            self.resume_restore_spawn_thread_permit,
            self.resume_restore_spawn_thread_live,
            self.resume_restore_spawn_thread_env,
            self.resume_restore_spawn_thread_codex_spawn,
            self.resume_restore_spawn_thread_finalize,
            self.resume_restore_spawn_thread_lifecycle,
        ];
        let mut sum = std::time::Duration::ZERO;
        for segment in segments.into_iter().flatten() {
            sum += segment;
        }
        debug_assert!(
            sum <= parent,
            "resume_restore_spawn_thread_* sub-laps sum to {sum:?}, exceeding resume_restore_spawn_thread {parent:?}"
        );
    }

    /// The `view_overlay_*` sub-laps tile the `live_thread_lifecycle_overlay`
    /// body: the first four bracket the per-step awaits and the last brackets
    /// the final status write. Guard that they never sum past the parent
    /// `view_lifecycle_overlay`, which catches a lap whose `elapsed()` is taken
    /// too late. `debug_assert!`, so inert in release builds.
    fn assert_lifecycle_overlay_decomposition(&self) {
        let Some(parent) = self.view_lifecycle_overlay else {
            return;
        };
        let segments = [
            self.view_overlay_is_loaded,
            self.view_overlay_agent_status,
            self.view_overlay_runtime_status,
            self.view_overlay_watch_status,
            self.view_overlay_active_turn,
            self.view_overlay_set_status,
        ];
        let mut sum = std::time::Duration::ZERO;
        for segment in segments.into_iter().flatten() {
            sum += segment;
        }
        debug_assert!(
            sum <= parent,
            "view_overlay_* sub-laps sum to {sum:?}, exceeding view_lifecycle_overlay {parent:?}"
        );
    }
}
const PERSIST_EXTENDED_HISTORY_DEPRECATION_SUMMARY: &str =
    "persistExtendedHistory is deprecated and ignored";
const PERSIST_EXTENDED_HISTORY_DEPRECATION_DETAILS: &str =
    "Remove this parameter. App-server always uses limited history persistence.";

fn thread_config_snapshot_sandbox_policy(
    config_snapshot: &ThreadConfigSnapshot,
) -> protocol::protocol::SandboxPolicy {
    let file_system_sandbox_policy = config_snapshot
        .permission_profile
        .file_system_sandbox_policy();
    codex_sandboxing_api::compatibility_sandbox_policy_for_permission_profile(
        &config_snapshot.permission_profile,
        &file_system_sandbox_policy,
        config_snapshot.permission_profile.network_sandbox_policy(),
        config_snapshot.cwd.as_path(),
    )
}

fn collect_resume_override_mismatches(
    request: &ThreadResumeParams,
    config_snapshot: &ThreadConfigSnapshot,
) -> Vec<String> {
    let mut mismatch_details = Vec::new();

    if let Some(requested_model) = request.model.as_deref()
        && requested_model != config_snapshot.model
    {
        mismatch_details.push(format!(
            "model requested={requested_model} active={}",
            config_snapshot.model
        ));
    }
    if let Some(requested_provider) = request.model_provider.as_deref()
        && requested_provider != config_snapshot.model_provider_id
    {
        mismatch_details.push(format!(
            "model_provider requested={requested_provider} active={}",
            config_snapshot.model_provider_id
        ));
    }
    if let Some(requested_service_tier) = request.service_tier.as_ref()
        && requested_service_tier != &config_snapshot.service_tier
    {
        mismatch_details.push(format!(
            "service_tier requested={requested_service_tier:?} active={:?}",
            config_snapshot.service_tier
        ));
    }
    if let Some(requested_cwd) = request.cwd.as_deref() {
        let requested_cwd_path = std::path::PathBuf::from(requested_cwd);
        if requested_cwd_path != config_snapshot.cwd.as_path() {
            mismatch_details.push(format!(
                "cwd requested={} active={}",
                requested_cwd_path.display(),
                config_snapshot.cwd.display()
            ));
        }
    }
    if let Some(requested_runtime_workspace_roots) = request.runtime_workspace_roots.as_ref() {
        let base_cwd = request
            .cwd
            .as_deref()
            .map(|cwd| {
                AbsolutePathBuf::resolve_path_against_base(cwd, config_snapshot.cwd.as_path())
            })
            .unwrap_or_else(|| config_snapshot.cwd.clone());
        let requested_runtime_workspace_roots = requested_runtime_workspace_roots
            .iter()
            .map(|path| AbsolutePathBuf::resolve_path_against_base(path, base_cwd.as_path()))
            .collect::<Vec<_>>();
        if requested_runtime_workspace_roots != config_snapshot.workspace_roots {
            mismatch_details.push(format!(
                "runtime_workspace_roots requested={requested_runtime_workspace_roots:?} active={:?}",
                config_snapshot.workspace_roots
            ));
        }
    }
    if let Some(requested_approval) = request.approval_policy.as_ref() {
        let active_approval: AskForApproval = config_snapshot.approval_policy.into();
        if requested_approval != &active_approval {
            mismatch_details.push(format!(
                "approval_policy requested={requested_approval:?} active={active_approval:?}"
            ));
        }
    }
    if let Some(requested_review_policy) = request.approvals_reviewer.as_ref() {
        let active_review_policy: app_server_protocol::ApprovalsReviewer =
            config_snapshot.approvals_reviewer.into();
        if requested_review_policy != &active_review_policy {
            mismatch_details.push(format!(
                "approvals_reviewer requested={requested_review_policy:?} active={active_review_policy:?}"
            ));
        }
    }
    if let Some(requested_sandbox) = request.sandbox.as_ref() {
        let active_sandbox = thread_config_snapshot_sandbox_policy(config_snapshot);
        let sandbox_matches = matches!(
            (requested_sandbox, &active_sandbox),
            (
                SandboxMode::ReadOnly,
                protocol::protocol::SandboxPolicy::ReadOnly { .. }
            ) | (
                SandboxMode::WorkspaceWrite,
                protocol::protocol::SandboxPolicy::WorkspaceWrite { .. }
            ) | (
                SandboxMode::DangerFullAccess,
                protocol::protocol::SandboxPolicy::DangerFullAccess
            ) | (
                SandboxMode::DangerFullAccess,
                protocol::protocol::SandboxPolicy::ExternalSandbox { .. }
            )
        );
        if !sandbox_matches {
            mismatch_details.push(format!(
                "sandbox requested={requested_sandbox:?} active={active_sandbox:?}"
            ));
        }
    }
    if request.permissions.is_some() {
        mismatch_details.push(format!(
            "permissions override was provided and ignored while running; active={:?}",
            config_snapshot.active_permission_profile
        ));
    }
    if let Some(requested_personality) = request.personality.as_ref()
        && config_snapshot.personality.as_ref() != Some(requested_personality)
    {
        mismatch_details.push(format!(
            "personality requested={requested_personality:?} active={:?}",
            config_snapshot.personality
        ));
    }

    if request.config.is_some() {
        mismatch_details
            .push("config overrides were provided and ignored while running".to_string());
    }
    if request.base_instructions.is_some() {
        mismatch_details
            .push("baseInstructions override was provided and ignored while running".to_string());
    }
    if request.developer_instructions.is_some() {
        mismatch_details.push(
            "developerInstructions override was provided and ignored while running".to_string(),
        );
    }
    mismatch_details
}

pub(super) fn native_agent_role_for_resume<'a>(
    session_source: Option<&'a protocol::protocol::SessionSource>,
    agent_metadata: Option<&'a codex_agent_runtime::AgentMetadata>,
) -> Option<&'a str> {
    let role = if let Some(protocol::protocol::SessionSource::SubAgent(
        protocol::protocol::SubAgentSource::ThreadSpawn {
            agent_role: Some(agent_role),
            ..
        },
    )) = session_source
    {
        Some(agent_role.as_str())
    } else {
        agent_metadata.and_then(|metadata| metadata.agent_role.as_deref())
    }?;

    if is_external_agent_provider_label(role) {
        return None;
    }

    Some(role)
}

fn is_external_agent_provider_label(label: &str) -> bool {
    is_external_cli_thread_provider_id(label)
}

#[cfg(test)]
mod thread_read_timings_tests {
    use super::ThreadReadTimings;
    use std::time::Duration;

    /// A projected attempt can time some steps and then fail, after which the
    /// same `ThreadReadTimings` is reused by the cold full path. The projected
    /// sub-laps must be cleared so the full-resume event cannot report
    /// projected numbers under the old field names.
    #[test]
    fn discard_projected_buckets_clears_only_projected_sub_laps() {
        let mut timings = ThreadReadTimings {
            trace_enabled: true,
            projected_resume_applied: true,
            auto_resume: Some(Duration::from_millis(1)),
            listener: Some(Duration::from_millis(2)),
            view: Some(Duration::from_millis(3)),
            persisted_history: Some(Duration::from_millis(4)),
            resume_state_db_get: Some(Duration::from_millis(5)),
            resume_subscriptions: Some(Duration::from_millis(6)),
            resume_config_load: Some(Duration::from_millis(7)),
            resume_apply_live: Some(Duration::from_millis(8)),
            resume_persist_reconciled: Some(Duration::from_millis(9)),
            resume_projected_read: Some(Duration::from_millis(10)),
            resume_live_config_refresh: Some(Duration::from_millis(11)),
            resume_owner_recheck: Some(Duration::from_millis(12)),
            resume_full_live_before: Some(true),
            ..ThreadReadTimings::default()
        };

        timings.discard_projected_buckets();

        assert_eq!(timings.resume_state_db_get, None);
        assert_eq!(timings.resume_subscriptions, None);
        assert_eq!(timings.resume_config_load, None);
        assert_eq!(timings.resume_apply_live, None);
        assert_eq!(timings.resume_persist_reconciled, None);
        assert_eq!(timings.resume_projected_read, None);
        assert_eq!(timings.resume_live_config_refresh, None);
        assert_eq!(timings.resume_owner_recheck, None);
        // Everything else is owned by the full path or the request as a whole
        // and must survive.
        assert_eq!(timings.auto_resume, Some(Duration::from_millis(1)));
        assert_eq!(timings.listener, Some(Duration::from_millis(2)));
        assert_eq!(timings.view, Some(Duration::from_millis(3)));
        assert_eq!(timings.persisted_history, Some(Duration::from_millis(4)));
        assert_eq!(timings.resume_full_live_before, Some(true));
    }

    /// A default timings struct starts with every lap unset, including the new
    /// lock/body/projected laps, so a request that never enables tracing emits
    /// no timing fields.
    #[test]
    fn default_timings_are_unset() {
        let timings = ThreadReadTimings::default();
        assert!(!timings.trace_enabled);
        assert_eq!(timings.resume_lock_wait, None);
        assert_eq!(timings.resume_body, None);
        assert_eq!(timings.resume_projected_read, None);
        assert_eq!(timings.resume_live_config_refresh, None);
        assert_eq!(timings.resume_owner_recheck, None);
        assert_eq!(timings.auto_resume, None);
        // Cold `thread/read` view sub-laps: unset until tracing fills them, so
        // a normal install never reads their clocks.
        assert_eq!(timings.view, None);
        assert_eq!(timings.view_store_read, None);
        assert_eq!(timings.view_thread_from_stored, None);
        assert_eq!(timings.view_subscriptions, None);
        assert_eq!(timings.view_recover_compaction, None);
        assert_eq!(timings.view_populate_turns, None);
        assert_eq!(timings.view_projection, None);
        assert_eq!(timings.view_build_turns, None);
        assert_eq!(timings.view_merge_tools, None);
        assert_eq!(timings.view_runtime_activity, None);
        assert_eq!(timings.view_prune, None);
        assert_eq!(timings.view_place_init, None);
        assert_eq!(timings.view_restore_facts, None);
        assert_eq!(timings.view_lifecycle_overlay, None);
        assert_eq!(timings.view_overlay_is_loaded, None);
        assert_eq!(timings.view_overlay_agent_status, None);
        assert_eq!(timings.view_overlay_runtime_status, None);
        assert_eq!(timings.view_overlay_watch_status, None);
        assert_eq!(timings.view_overlay_active_turn, None);
        assert_eq!(timings.view_overlay_set_status, None);
        assert_eq!(timings.view_reconcile_commands, None);
        // Live runtime-projection view sub-laps: also unset until tracing
        // fills them.
        assert_eq!(timings.view_live_display_snapshot, None);
        assert_eq!(timings.view_legacy_upgrade_probe, None);
        assert_eq!(timings.view_materialize_items, None);
        assert_eq!(timings.view_project_snapshots, None);
        assert_eq!(timings.view_effective_init_context, None);
        // Inner laps of `view_project_snapshots` and the cached-turn
        // hit/miss observation: all unset until tracing fills them.
        assert_eq!(timings.view_proj_build_thread, None);
        assert_eq!(timings.view_proj_presentation, None);
        assert_eq!(timings.view_proj_stats, None);
        assert_eq!(timings.view_proj_subscriptions, None);
        assert_eq!(timings.view_proj_turns, None);
        assert_eq!(timings.view_proj_active_commands, None);
        assert_eq!(timings.view_proj_turns_copy, None);
        assert_eq!(timings.view_proj_turns_clear, None);
        assert_eq!(timings.view_proj_turns_cache_hit, None);
    }

    /// The lock wait and body must partition the parent `auto_resume` lap.
    #[test]
    fn auto_resume_decomposition_holds() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            auto_resume: Some(Duration::from_millis(10)),
            resume_lock_wait: Some(Duration::from_millis(7)),
            resume_body: Some(Duration::from_millis(3)),
            ..ThreadReadTimings::default()
        };
        timings.assert_auto_resume_decomposition();
    }

    #[test]
    #[should_panic(expected = "exceeds auto_resume")]
    fn auto_resume_decomposition_rejects_overflow() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            auto_resume: Some(Duration::from_millis(10)),
            resume_lock_wait: Some(Duration::from_millis(7)),
            resume_body: Some(Duration::from_millis(5)),
            ..ThreadReadTimings::default()
        };
        timings.assert_auto_resume_decomposition();
    }

    /// The inner projection laps must decompose `view_project_snapshots`: their
    /// sum may not exceed the parent, which is what catches a lap whose
    /// `elapsed()` is taken too late and becomes "start to function end".
    #[test]
    fn projection_decomposition_holds_within_parent() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            view_project_snapshots: Some(Duration::from_millis(100)),
            view_proj_build_thread: Some(Duration::from_millis(5)),
            view_proj_presentation: Some(Duration::from_millis(1)),
            view_proj_stats: Some(Duration::from_millis(20)),
            view_proj_subscriptions: Some(Duration::from_millis(2)),
            view_proj_turns: Some(Duration::from_millis(40)),
            view_proj_active_commands: Some(Duration::from_millis(3)),
            view_proj_turns_copy: Some(Duration::from_millis(25)),
            view_proj_turns_clear: None,
            ..ThreadReadTimings::default()
        };
        timings.assert_projection_decomposition();
    }

    /// A late `elapsed()` turns a lap into the cumulative "start to function
    /// end" value, which can exceed the parent lap. The guard must reject it.
    #[test]
    #[should_panic(expected = "exceeding view_project_snapshots")]
    fn projection_decomposition_rejects_overflow() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            view_project_snapshots: Some(Duration::from_millis(50)),
            view_proj_build_thread: Some(Duration::from_millis(160)),
            view_proj_turns: Some(Duration::from_millis(130)),
            ..ThreadReadTimings::default()
        };
        timings.assert_projection_decomposition();
    }

    /// The outer spawn-thread laps tile `resume_restore_spawn_thread`; a valid
    /// decomposition (sum at or below the parent) must pass.
    #[test]
    fn spawn_thread_decomposition_holds_within_parent() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            resume_restore_spawn_thread: Some(Duration::from_millis(400)),
            resume_restore_spawn_thread_permit: Some(Duration::from_millis(2)),
            resume_restore_spawn_thread_live: Some(Duration::from_millis(1)),
            resume_restore_spawn_thread_env: Some(Duration::from_millis(1)),
            resume_restore_spawn_thread_codex_spawn: Some(Duration::from_millis(300)),
            resume_restore_spawn_thread_finalize: Some(Duration::from_millis(90)),
            resume_restore_spawn_thread_lifecycle: Some(Duration::from_millis(5)),
            ..ThreadReadTimings::default()
        };
        timings.assert_spawn_thread_decomposition();
    }

    /// A late `elapsed()` inflates a sub-lap past the parent; the guard must
    /// reject it rather than let it masquerade as a hotspot.
    #[test]
    #[should_panic(expected = "exceeding resume_restore_spawn_thread")]
    fn spawn_thread_decomposition_rejects_overflow() {
        let timings = ThreadReadTimings {
            trace_enabled: true,
            resume_restore_spawn_thread: Some(Duration::from_millis(100)),
            resume_restore_spawn_thread_codex_spawn: Some(Duration::from_millis(80)),
            resume_restore_spawn_thread_finalize: Some(Duration::from_millis(40)),
            ..ThreadReadTimings::default()
        };
        timings.assert_spawn_thread_decomposition();
    }

    /// With tracing off, the timed projection builder must leave every view
    /// sub-lap unset (no clock read) and return exactly the untimed result.
    #[test]
    fn timed_projection_reads_no_clock_when_tracing_is_off() {
        use super::thread_read_activity_projection::build_display_turns_from_rollout_items_for_thread;
        use super::thread_read_activity_projection::build_display_turns_from_rollout_items_for_thread_timed;
        use super::RolloutItem;
        use protocol::ThreadId;

        let items: Vec<RolloutItem> = Vec::new();
        let thread_id = ThreadId::new();
        let mut timings = ThreadReadTimings::default();
        assert!(!timings.trace_enabled);

        let timed =
            build_display_turns_from_rollout_items_for_thread_timed(&items, thread_id, Some(&mut timings));
        let untimed = build_display_turns_from_rollout_items_for_thread(&items, thread_id);

        // Identical output: instrumentation must not change the result.
        assert_eq!(timed, untimed);
        // No clock was read, so every view sub-lap stays unset.
        assert_eq!(timings.view_projection, None);
        assert_eq!(timings.view_build_turns, None);
        assert_eq!(timings.view_merge_tools, None);
    }
}

#[cfg(test)]
pub(super) fn resume_config_cwd(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Option<PathBuf> {
    resume_config_cwd_candidates(thread_history, persisted_metadata, stored_thread_cwd)
        .into_iter()
        .next()
}

#[cfg(test)]
pub(super) fn resume_agent_role_cwd(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Option<PathBuf> {
    resume_agent_role_cwd_candidates(thread_history, persisted_metadata, stored_thread_cwd)
        .into_iter()
        .next()
}

pub(super) async fn load_resume_config_for_agent_role(
    config_manager: &ConfigManager,
    request_overrides: Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: ConfigOverrides,
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<PathBuf>,
    resume_agent_role: Option<&str>,
    prefer_persisted_cwd: bool,
    persisted_model_provider_override: bool,
) -> Result<Config, JSONRPCErrorError> {
    load_resume_config_for_agent_role_with_live_layers(
        config_manager,
        request_overrides,
        typesafe_overrides,
        thread_history,
        persisted_metadata,
        stored_thread_cwd,
        resume_agent_role,
        prefer_persisted_cwd,
        persisted_model_provider_override,
        None,
    )
    .await
}

/// Whether a missing provider should fall back to the default provider instead
/// of failing the resume.
///
/// Only a provider that came from persisted thread metadata may be dropped: if
/// the user removed that provider from `config.toml`, the old thread can no
/// longer honor it, but a caller's explicit `model_provider` selection is still
/// a real error the caller must see. The default provider itself must resolve
/// (checked separately) so a misconfigured default still reports the original
/// error rather than silently switching.
#[allow(clippy::too_many_arguments)]
pub(super) async fn load_resume_config_for_agent_role_with_live_layers(
    config_manager: &ConfigManager,
    request_overrides: Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: ConfigOverrides,
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<PathBuf>,
    resume_agent_role: Option<&str>,
    prefer_persisted_cwd: bool,
    persisted_model_provider_override: bool,
    live_layers: Option<&[config_service::ConfigLayerEntry]>,
) -> Result<Config, JSONRPCErrorError> {
    load_resume_config_for_agent_role_with_live_layers_timed(
        config_manager,
        request_overrides,
        typesafe_overrides,
        thread_history,
        persisted_metadata,
        stored_thread_cwd,
        resume_agent_role,
        prefer_persisted_cwd,
        persisted_model_provider_override,
        live_layers,
        None,
    )
    .await
}

/// Opt-in sub-laps for `resume_load_config_ms`, recorded only when the caller
/// passes a sink (i.e. under the existing phase-timing gate).
#[derive(Default)]
pub(super) struct ResumeConfigTimings {
    pub(super) provider_fallback_check: Option<std::time::Duration>,
    pub(super) fallback_reload: Option<std::time::Duration>,
    pub(super) load_for_cwd: Option<std::time::Duration>,
    pub(super) retain_live_flags: Option<std::time::Duration>,
    pub(super) apply_role: Option<std::time::Duration>,
    pub(super) role: Option<codex_agent_runtime::RoleConfigTimings>,
    pub(super) total: Option<std::time::Duration>,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn load_resume_config_for_agent_role_with_live_layers_timed(
    config_manager: &ConfigManager,
    mut request_overrides: Option<HashMap<String, serde_json::Value>>,
    mut typesafe_overrides: ConfigOverrides,
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<PathBuf>,
    resume_agent_role: Option<&str>,
    prefer_persisted_cwd: bool,
    persisted_model_provider_override: bool,
    live_layers: Option<&[config_service::ConfigLayerEntry]>,
    mut timings: Option<&mut ResumeConfigTimings>,
) -> Result<Config, JSONRPCErrorError> {
    let total_started = timings.as_ref().map(|_| std::time::Instant::now());
    let clear_reasoning_effort = request_overrides
        .as_mut()
        .and_then(|overrides| overrides.get("model_reasoning_effort"))
        .is_some_and(serde_json::Value::is_null);
    if clear_reasoning_effort && let Some(overrides) = request_overrides.as_mut() {
        overrides.remove("model_reasoning_effort");
    }
    let cwd_candidates = if resume_agent_role.is_some() {
        resume_agent_role_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    } else if prefer_persisted_cwd {
        resume_agent_role_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    } else {
        resume_config_cwd_candidates(
            thread_history,
            persisted_metadata,
            stored_thread_cwd.as_ref(),
        )
    };
    let resume_cwd = cwd_candidates.first().cloned();

    let (mut config, fallback_warning) = load_resume_config_with_vanished_provider_fallback(
        config_manager,
        &mut request_overrides,
        &mut typesafe_overrides,
        persisted_model_provider_override,
        resume_cwd,
        timings.as_deref_mut(),
    )
    .await?;
    let retain_started = timings.as_ref().map(|_| std::time::Instant::now());
    if let Some(layers) = live_layers {
        config = config_manager
            .retain_live_caller_capability_flags(config, layers, typesafe_overrides.clone())
            .await
            .map_err(|err| config_load_error(&err))?;
    }
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), retain_started) {
        timings.retain_live_flags = Some(started.elapsed());
    }
    // Apply after the optional live-layer rebuild: that path constructs a fresh
    // `Config` and would otherwise drop the fallback warning. The agent-role
    // rebuild below does the same, so the no-role path returns here and the
    // role paths push again after their own rebuild.
    let push_fallback_warning = |config: &mut Config| {
        if let Some(warning) = fallback_warning.as_ref() {
            config.startup_warnings.push(warning.clone());
        }
    };
    push_fallback_warning(&mut config);
    if clear_reasoning_effort {
        config.model_reasoning_effort = None;
    }

    let Some(agent_role) = resume_agent_role else {
        if let (Some(timings), Some(started)) = (timings, total_started) {
            timings.total = Some(started.elapsed());
        }
        return Ok(config);
    };
    let role_started = timings.as_ref().map(|_| std::time::Instant::now());
    let mut role_timings = timings
        .as_ref()
        .map(|_| codex_agent_runtime::RoleConfigTimings::default());
    let role_result = codex_agent_runtime::apply_role_to_config_with_timings(
        &mut config,
        Some(agent_role),
        role_timings.as_mut(),
    )
    .await;
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), role_started) {
        timings.apply_role = Some(started.elapsed());
        timings.role = role_timings.take();
    }
    match role_result {
        Ok(()) => {
            // `apply_role_to_config` rebuilds `Config` from a fresh layer stack,
            // dropping startup warnings, so re-apply the fallback warning.
            push_fallback_warning(&mut config);
            if let (Some(timings), Some(started)) = (timings, total_started) {
                timings.total = Some(started.elapsed());
            }
            Ok(config)
        }
        Err(err) if is_unknown_agent_type_error(&err) => {
            let mut last_err = err;
            for cwd in cwd_candidates.into_iter().skip(1) {
                let (mut config, retry_fallback_warning) =
                    load_resume_config_with_vanished_provider_fallback(
                        config_manager,
                        &mut request_overrides,
                        &mut typesafe_overrides,
                        persisted_model_provider_override,
                        Some(cwd),
                        /*timings*/ None,
                    )
                    .await?;
                if let Some(layers) = live_layers {
                    config = config_manager
                        .retain_live_caller_capability_flags(
                            config,
                            layers,
                            typesafe_overrides.clone(),
                        )
                        .await
                        .map_err(|err| config_load_error(&err))?;
                }
                if clear_reasoning_effort {
                    config.model_reasoning_effort = None;
                }
                match codex_agent_runtime::apply_role_to_config(&mut config, Some(agent_role)).await
                {
                    Ok(()) => {
                        // `apply_role_to_config` rebuilds `Config` and drops
                        // startup warnings. The main path may already have
                        // recorded a vanished-provider warning before this cwd
                        // retry ran, and this retry may add its own; both must
                        // survive the rebuild. They cannot both be set: once the
                        // main path falls back it clears the persisted provider,
                        // so the retry cannot observe it again.
                        push_fallback_warning(&mut config);
                        if let Some(warning) = retry_fallback_warning {
                            config.startup_warnings.push(warning);
                        }
                        if let (Some(timings), Some(started)) = (timings, total_started) {
                            timings.total = Some(started.elapsed());
                        }
                        return Ok(config);
                    }
                    Err(err) if is_unknown_agent_type_error(&err) => {
                        last_err = err;
                    }
                    Err(err) => return Err(invalid_request(err)),
                }
            }
            Err(invalid_request(last_err))
        }
        Err(err) => Err(invalid_request(err)),
    }
}

/// Loads the resume config, falling back only when a *persisted* provider has
/// vanished from the current config.
///
/// A persisted provider that no longer exists makes `load_for_cwd` fail with
/// `NotFound`. Resolve that question only after such a failure instead of
/// probing the layer stack first: the probe re-reads every config layer on each
/// resume, doubling the common-case cost even though the fallback almost never
/// applies. Any other error, or a NotFound that is not explained by a vanished
/// persisted provider, is returned unchanged.
async fn load_resume_config_with_vanished_provider_fallback(
    config_manager: &ConfigManager,
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_model_provider_override: bool,
    cwd: Option<PathBuf>,
    timings: Option<&mut ResumeConfigTimings>,
) -> Result<(Config, Option<String>), JSONRPCErrorError> {
    let mut timings = timings;
    let load_started = timings.as_ref().map(|_| std::time::Instant::now());
    let loaded = config_manager
        .load_for_cwd(
            request_overrides.clone(),
            typesafe_overrides.clone(),
            cwd.clone(),
        )
        .await;
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), load_started) {
        timings.load_for_cwd = Some(started.elapsed());
    }
    let err = match loaded {
        Ok(config) => return Ok((config, None)),
        Err(err) => err,
    };
    if !persisted_model_provider_override || err.kind() != std::io::ErrorKind::NotFound {
        return Err(config_load_error(&err));
    }

    let fallback_check_started = timings.as_ref().map(|_| std::time::Instant::now());
    let warning = match typesafe_overrides.model_provider.as_deref() {
        Some(provider) if !provider.is_empty() => {
            persisted_provider_fallback_warning(
                config_manager,
                cwd.clone(),
                provider,
                typesafe_overrides.config_profile.as_deref(),
            )
            .await
        }
        _ => None,
    };
    if let (Some(timings), Some(started)) = (timings.as_deref_mut(), fallback_check_started) {
        timings.provider_fallback_check = Some(started.elapsed());
    }
    let Some(warning) = warning else {
        return Err(config_load_error(&err));
    };

    typesafe_overrides.model_provider = None;
    typesafe_overrides.model = None;
    // Reasoning effort is part of the same persisted model trio; leaving it
    // would apply a stale model's effort to the default provider's model.
    if let Some(overrides) = request_overrides.as_mut() {
        overrides.remove("model_reasoning_effort");
    }
    let reload_started = timings.as_ref().map(|_| std::time::Instant::now());
    let reloaded = config_manager
        .load_for_cwd(request_overrides.clone(), typesafe_overrides.clone(), cwd)
        .await
        .map_err(|err| config_load_error(&err))?;
    if let (Some(timings), Some(started)) = (timings, reload_started) {
        timings.fallback_reload = Some(started.elapsed());
    }
    Ok((reloaded, Some(warning)))
}

/// The effective config plus the provider IDs `Config::load` can resolve for it.
struct ResolvedProviderIds {
    effective: toml::Value,
    ids: std::collections::HashSet<String>,
}

/// Provider IDs `Config::load` can resolve for the given cwd, mirroring
/// `load_config.rs`: built-in providers, `model_providers`, and any
/// `model_options` entry with an inline `base_url` (which synthesizes a
/// provider entry). Used only to decide whether a persisted provider vanished.
///
/// Returns `None` when the layer stack itself cannot be read. The caller then
/// leaves the decision to the real `load_for_cwd` path, so a transient
/// layer-read failure never turns into a resume failure that the original load
/// would not have produced.
async fn configured_provider_ids(
    config_manager: &ConfigManager,
    cwd: Option<PathBuf>,
) -> Option<ResolvedProviderIds> {
    let cwd = match cwd.map(AbsolutePathBuf::relative_to_current_dir).transpose() {
        Ok(cwd) => cwd,
        Err(err) => {
            tracing::warn!("resume provider existence check skipped: bad cwd: {err}");
            return None;
        }
    };
    let layers = match config_manager.load_config_layers(cwd).await {
        Ok(layers) => layers,
        Err(err) => {
            tracing::warn!(
                "resume provider existence check skipped; falling back to load: {err}"
            );
            return None;
        }
    };
    let effective = layers.effective_config();
    let mut ids = model_service_api::built_in_model_providers(/*openai_base_url*/ None)
        .into_keys()
        .collect::<std::collections::HashSet<_>>();
    let table = effective.as_table();
    if let Some(providers) = table
        .and_then(|table| table.get("model_providers"))
        .and_then(|value| value.as_table())
    {
        ids.extend(providers.keys().cloned());
    }
    if let Some(options) = table
        .and_then(|table| table.get("model_options"))
        .and_then(|value| value.as_array())
    {
        for option in options {
            let Some(option) = option.as_table() else {
                continue;
            };
            // Inline provider config requires a base_url, matching
            // `ModelOptionToml::has_inline_provider_config`.
            if option.get("base_url").is_some()
                && let Some(provider) = option.get("provider").and_then(|value| value.as_str())
            {
                ids.insert(provider.to_string());
            }
        }
    }
    Some(ResolvedProviderIds {
        effective,
        ids,
    })
}

/// Build the user-facing warning for dropping a vanished persisted provider,
/// or `None` when the provider still exists, the default is also unresolvable,
/// or the layer stack could not be read.
///
/// The default provider must resolve, otherwise falling back would just swap one
/// "provider not found" error for another; in that case the caller keeps the
/// original load failure instead of silently switching.
async fn persisted_provider_fallback_warning(
    config_manager: &ConfigManager,
    cwd: Option<PathBuf>,
    provider_id: &str,
    harness_config_profile: Option<&str>,
) -> Option<String> {
    let resolved = configured_provider_ids(config_manager, cwd).await?;
    if resolved.ids.contains(provider_id) {
        return None;
    }
    // Mirror `load_config.rs:219-244` and `:692-695` exactly. The active profile
    // is the harness override, else the top-level `profile`; then the provider
    // id is that profile's `model_provider`, else the top-level
    // `model_provider`, else `openai`. (`ConfigOverrides.model_provider` is
    // already cleared by the caller, so it does not participate here.)
    let table = resolved.effective.as_table();
    let top_level = |key: &str| {
        table
            .and_then(|table| table.get(key))
            .and_then(|value| value.as_str())
    };
    let active_profile = harness_config_profile.or_else(|| top_level("profile"));
    let profile_provider = active_profile
        .and_then(|profile| {
            table
                .and_then(|table| table.get("profiles"))
                .and_then(|profiles| profiles.get(profile))
        })
        .and_then(|profile| profile.get("model_provider"))
        .and_then(|value| value.as_str());
    let default_id = profile_provider
        .or_else(|| top_level("model_provider"))
        .unwrap_or("openai");
    if !resolved.ids.contains(default_id) {
        return None;
    }
    Some(format!(
        "The model provider `{provider_id}` from this thread's saved configuration \
         no longer exists; resumed on the default provider."
    ))
}

fn resume_config_cwd_candidates(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for cwd in [
        thread_history.session_cwd(),
        persisted_metadata.map(|metadata| metadata.cwd.clone()),
        stored_thread_cwd.cloned(),
    ]
    .into_iter()
    .flatten()
    {
        if !candidates.iter().any(|candidate| candidate == &cwd) {
            candidates.push(cwd);
        }
    }
    candidates
}

fn resume_agent_role_cwd_candidates(
    thread_history: &InitialHistory,
    persisted_metadata: Option<&ThreadMetadata>,
    stored_thread_cwd: Option<&PathBuf>,
) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    for cwd in [
        persisted_metadata.map(|metadata| metadata.cwd.clone()),
        stored_thread_cwd.cloned(),
        thread_history.session_cwd(),
    ]
    .into_iter()
    .flatten()
    {
        if !candidates.iter().any(|candidate| candidate == &cwd) {
            candidates.push(cwd);
        }
    }
    candidates
}

fn is_unknown_agent_type_error(err: &str) -> bool {
    err.starts_with("unknown agent_type ")
}

pub(super) fn merge_persisted_resume_metadata(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &ThreadMetadata,
) {
    let stale_projection_replayed =
        persisted_metadata
            .run_config
            .as_ref()
            .is_some_and(|run_config| {
                resume_request_replays_stale_model_projection(
                    request_overrides.as_ref(),
                    typesafe_overrides,
                    persisted_metadata,
                    run_config,
                )
            });
    if stale_projection_replayed
        || !has_model_resume_override(request_overrides.as_ref(), typesafe_overrides)
    {
        if let Some(run_config) = persisted_metadata.run_config.as_ref() {
            typesafe_overrides.model = Some(run_config.model.clone());
            typesafe_overrides.model_provider = Some(run_config.model_provider.clone());
            typesafe_overrides.service_tier = Some(run_config.service_tier.clone());
            request_overrides.get_or_insert_with(HashMap::new).insert(
                "model_reasoning_effort".to_string(),
                run_config
                    .reasoning_effort
                    .map(|effort| serde_json::Value::String(effort.to_string()))
                    .unwrap_or(serde_json::Value::Null),
            );
        } else {
            typesafe_overrides.model = persisted_metadata.model.clone();
            typesafe_overrides.model_provider = Some(persisted_metadata.model_provider.clone());

            if let Some(reasoning_effort) = persisted_metadata.reasoning_effort {
                request_overrides.get_or_insert_with(HashMap::new).insert(
                    "model_reasoning_effort".to_string(),
                    serde_json::Value::String(reasoning_effort.to_string()),
                );
            }
        }
    }

    if typesafe_overrides.approval_policy.is_none()
        && let Some(approval_policy) = parse_persisted_enum::<protocol::protocol::AskForApproval>(
            &persisted_metadata.approval_mode,
        )
    {
        typesafe_overrides.approval_policy = Some(approval_policy);
    }

    if typesafe_overrides.sandbox_mode.is_none()
        && typesafe_overrides.permission_profile.is_none()
        && typesafe_overrides.default_permissions.is_none()
    {
        typesafe_overrides.sandbox_mode =
            parse_persisted_enum::<protocol::config_types::SandboxMode>(
                &persisted_metadata.sandbox_policy,
            )
            .or_else(|| {
                parse_persisted_enum::<protocol::protocol::SandboxPolicy>(
                    &persisted_metadata.sandbox_policy,
                )
                .map(|sandbox_policy| match sandbox_policy {
                    protocol::protocol::SandboxPolicy::ReadOnly { .. } => {
                        protocol::config_types::SandboxMode::ReadOnly
                    }
                    protocol::protocol::SandboxPolicy::WorkspaceWrite { .. } => {
                        protocol::config_types::SandboxMode::WorkspaceWrite
                    }
                    protocol::protocol::SandboxPolicy::DangerFullAccess
                    | protocol::protocol::SandboxPolicy::ExternalSandbox { .. } => {
                        protocol::config_types::SandboxMode::DangerFullAccess
                    }
                })
            });
    }
}

pub(super) fn merge_persisted_resume_metadata_from_history(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &mut ThreadMetadata,
    thread_history: &InitialHistory,
) -> bool {
    let rollout_items: &[RolloutItem] = match thread_history {
        InitialHistory::New | InitialHistory::Cleared => &[],
        InitialHistory::Resumed(resumed) => resumed.history.as_slice(),
        InitialHistory::Forked(items) => items.as_slice(),
    };
    // Callers such as `thread/resume` may pass an explicit model selection.
    // History reconciliation must not override a caller's explicit choice.
    let caller_selected_model =
        has_model_resume_override(request_overrides.as_ref(), typesafe_overrides);
    let latest_run_config = latest_thread_run_config(rollout_items);
    let run_config_changed = latest_run_config
        .as_ref()
        .is_some_and(|run_config| persisted_metadata.run_config.as_ref() != Some(run_config));
    if let Some(run_config) = latest_run_config {
        persisted_metadata.run_config = Some(run_config);
    }
    // Order matters: stale-projection repair compares the resume request
    // against the pre-reconcile projection, so it must run before reconcile
    // rewrites the model columns.
    merge_persisted_resume_metadata(request_overrides, typesafe_overrides, persisted_metadata);
    let projection_changed =
        reconcile_thread_metadata_with_last_model_fact(persisted_metadata, rollout_items);
    // `merge_persisted_resume_metadata` still prefers the run config for the
    // model trio. A `turn_context` as the newest fact means later turns
    // superseded that run config, so the reconciled projection wins instead.
    let superseded_by_turn_context = last_model_fact(rollout_items)
        .is_some_and(|fact| fact.model_provider.is_none());
    if !caller_selected_model && superseded_by_turn_context {
        seed_model_overrides_from_reconciled_metadata(
            request_overrides,
            typesafe_overrides,
            persisted_metadata,
        );
    }
    // A superseded run config is kept in memory as the recorded explicit set,
    // but writing it back would rewrite the model columns with the stale value.
    let persistable_run_config_change =
        run_config_changed && run_config_matches_projection(persisted_metadata);
    persistable_run_config_change || projection_changed
}

/// Reconcile persisted metadata against a loaded thread's live run config.
///
/// The projected read only has the head-only rollout snapshot. On the warm
/// `turn/start` path the tail scan is skipped, so the snapshot usually carries
/// no run config at all — only one the head happened to collect before the
/// summary was satisfied. It also drops `turn_context`, so it cannot tell
/// whether a later `turn_context` superseded any run config it does carry.
/// Deriving model facts from it would guess. A loaded thread's own config
/// snapshot is the newest state of this rollout, so it is the only trustworthy
/// source on this path.
///
/// Returns whether persisted metadata needed a durable correction. Unless the
/// caller passed an explicit model selection, the model trio of the resume
/// overrides is seeded from the live config: the caller goes on to apply them
/// to that same live session, so leaving them empty would replay config-file
/// defaults over the thread's own run configuration.
pub(super) fn merge_persisted_resume_metadata_from_live_config(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &mut ThreadMetadata,
    live_config: &ThreadConfigSnapshot,
) -> bool {
    let caller_selected_model =
        has_model_resume_override(request_overrides.as_ref(), typesafe_overrides);
    merge_persisted_resume_metadata(request_overrides, typesafe_overrides, persisted_metadata);
    let projection_changed =
        reconcile_thread_metadata_with_live_config(persisted_metadata, live_config);
    if !caller_selected_model {
        seed_model_overrides_from_live_config(request_overrides, typesafe_overrides, live_config);
    }
    // The stored run config is a derived repair target too: once the projection
    // is authoritative, a run config that disagrees with it is stale and must be
    // rewritten even though no model column changed. Threads without a run
    // config have nothing to repair.
    let run_config_stale = persisted_metadata.run_config.is_some()
        && !run_config_matches_projection(persisted_metadata);
    if run_config_stale {
        // Keep the in-memory projection coherent with what is about to be
        // persisted, so callers that read the repaired run config from this
        // metadata (rather than re-reading the DB) see the new value.
        persisted_metadata.run_config = reconciled_run_config(persisted_metadata);
    }
    projection_changed || run_config_stale
}

pub(super) fn latest_thread_run_config(
    items: &[RolloutItem],
) -> Option<protocol::protocol::ThreadRunConfig> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
            Some(event.run_config.clone())
        }
        _ => None,
    })
}

fn parse_persisted_enum<T>(value: &str) -> Option<T>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_str(value)
        .or_else(|_| serde_json::from_value(serde_json::Value::String(value.to_string())))
        .ok()
}

fn normalize_thread_list_cwd_filters(
    cwd: Option<ThreadListCwdFilter>,
) -> Result<Option<Vec<PathBuf>>, JSONRPCErrorError> {
    let Some(cwd) = cwd else {
        return Ok(None);
    };

    let cwds = match cwd {
        ThreadListCwdFilter::One(cwd) => vec![cwd],
        ThreadListCwdFilter::Many(cwds) => cwds,
    };
    let mut normalized_cwds = Vec::with_capacity(cwds.len());
    for cwd in cwds {
        let cwd = AbsolutePathBuf::relative_to_current_dir(cwd.as_str())
            .map(AbsolutePathBuf::into_path_buf)
            .map_err(|err| {
                invalid_params(format!("invalid thread/list cwd filter `{cwd}`: {err}"))
            })?;
        normalized_cwds.push(cwd);
    }

    Ok(Some(normalized_cwds))
}

fn has_model_resume_override(
    request_overrides: Option<&HashMap<String, serde_json::Value>>,
    typesafe_overrides: &ConfigOverrides,
) -> bool {
    typesafe_overrides.model.is_some()
        || typesafe_overrides.model_provider.is_some()
        || typesafe_overrides.service_tier.is_some()
        || request_overrides.is_some_and(|overrides| overrides.contains_key("model"))
        || request_overrides
            .is_some_and(|overrides| overrides.contains_key("model_reasoning_effort"))
}

fn resume_request_replays_stale_model_projection(
    request_overrides: Option<&HashMap<String, serde_json::Value>>,
    typesafe_overrides: &ConfigOverrides,
    persisted_metadata: &ThreadMetadata,
    run_config: &protocol::protocol::ThreadRunConfig,
) -> bool {
    if persisted_metadata.model.as_deref() == Some(run_config.model.as_str())
        && persisted_metadata.model_provider == run_config.model_provider
    {
        return false;
    }
    let requested_model = typesafe_overrides.model.as_deref().or_else(|| {
        request_overrides
            .and_then(|overrides| overrides.get("model"))
            .and_then(serde_json::Value::as_str)
    });
    let requested_provider = typesafe_overrides.model_provider.as_deref();
    let reasoning_effort_matches = request_overrides
        .and_then(|overrides| overrides.get("model_reasoning_effort"))
        .is_none_or(|value| match value {
            serde_json::Value::Null => run_config.reasoning_effort.is_none(),
            serde_json::Value::String(value) => run_config
                .reasoning_effort
                .is_some_and(|effort| effort.to_string() == *value),
            _ => false,
        });
    requested_model.is_some_and(|model| persisted_metadata.model.as_deref() == Some(model))
        && requested_provider.is_some_and(|provider| persisted_metadata.model_provider == provider)
        && reasoning_effort_matches
        && typesafe_overrides
            .service_tier
            .as_ref()
            .is_none_or(|service_tier| service_tier == &run_config.service_tier)
}

/// The last durable model fact in a rollout.
///
/// `thread_metadata_sync` writes `model` for both `TurnContext` and
/// `ThreadRunConfigUpdated`, so file order decides which is newest. A run
/// config only records an explicit `thread/runConfig/set`; later turns keep
/// writing `turn_context`, which makes the run config stale. Reconciliation
/// must therefore follow the same last-fact rule instead of preferring the
/// run config.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LastModelFact {
    pub(super) model: String,
    /// `turn_context` carries no provider, so a provider is only known when
    /// the newest fact is a run config.
    pub(super) model_provider: Option<String>,
    pub(super) reasoning_effort: Option<protocol::openai_models::ReasoningEffort>,
}

pub(super) fn last_model_fact(items: &[RolloutItem]) -> Option<LastModelFact> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => Some(LastModelFact {
            model: event.run_config.model.clone(),
            model_provider: Some(event.run_config.model_provider.clone()),
            reasoning_effort: event.run_config.reasoning_effort,
        }),
        RolloutItem::TurnContext(turn_context) => Some(LastModelFact {
            model: turn_context.model.clone(),
            model_provider: None,
            reasoning_effort: turn_context.effort,
        }),
        _ => None,
    })
}

fn reconcile_thread_metadata_with_last_model_fact(
    metadata: &mut ThreadMetadata,
    items: &[RolloutItem],
) -> bool {
    let Some(fact) = last_model_fact(items) else {
        return false;
    };
    let model_changed = metadata.model.as_deref() != Some(fact.model.as_str());
    let provider_changed = fact
        .model_provider
        .as_ref()
        .is_some_and(|provider| metadata.model_provider != *provider);
    let reasoning_changed = fact.reasoning_effort != metadata.reasoning_effort;
    if model_changed {
        metadata.model = Some(fact.model);
    }
    if let Some(model_provider) = fact.model_provider {
        metadata.model_provider = model_provider;
    }
    if reasoning_changed {
        metadata.reasoning_effort = fact.reasoning_effort;
    }
    model_changed || provider_changed || reasoning_changed
}

/// Apply a loaded thread's live run config to persisted metadata.
///
/// The live session is the durable writer for these columns
/// (`thread_metadata_sync` writes them as items are appended), so it is newer
/// than any read-time projection. This path never invents a model fact: it
/// only copies what the live thread already owns.
fn reconcile_thread_metadata_with_live_config(
    metadata: &mut ThreadMetadata,
    live_config: &ThreadConfigSnapshot,
) -> bool {
    let model_changed = metadata.model.as_deref() != Some(live_config.model.as_str());
    let provider_changed = metadata.model_provider != live_config.model_provider_id;
    let reasoning_changed = metadata.reasoning_effort != live_config.reasoning_effort;
    if model_changed {
        metadata.model = Some(live_config.model.clone());
    }
    if provider_changed {
        metadata.model_provider = live_config.model_provider_id.clone();
    }
    if reasoning_changed {
        metadata.reasoning_effort = live_config.reasoning_effort;
    }
    model_changed || provider_changed || reasoning_changed
}

/// Overwrite the model trio of resume overrides from reconciled metadata.
///
/// A run config only records an explicit `thread/runConfig/set`, so it can be
/// older than later `turn_context` facts. The reconciled projection is the
/// newest fact, so it supplies model, provider and effort.
fn seed_model_overrides_from_reconciled_metadata(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    persisted_metadata: &ThreadMetadata,
) {
    typesafe_overrides.model = persisted_metadata.model.clone();
    typesafe_overrides.model_provider = Some(persisted_metadata.model_provider.clone());
    set_override_reasoning_effort(
        request_overrides,
        persisted_metadata.reasoning_effort,
    );
}

/// Overwrite the model trio of resume overrides from a loaded thread's config.
///
/// The caller applies the resulting config back to that same live session, so
/// the live values are the only ones that cannot regress it.
fn seed_model_overrides_from_live_config(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    typesafe_overrides: &mut ConfigOverrides,
    live_config: &ThreadConfigSnapshot,
) {
    typesafe_overrides.model = Some(live_config.model.clone());
    typesafe_overrides.model_provider = Some(live_config.model_provider_id.clone());
    typesafe_overrides.service_tier = Some(live_config.service_tier.clone());
    set_override_reasoning_effort(request_overrides, live_config.reasoning_effort);
}

fn set_override_reasoning_effort(
    request_overrides: &mut Option<HashMap<String, serde_json::Value>>,
    reasoning_effort: Option<protocol::openai_models::ReasoningEffort>,
) {
    request_overrides.get_or_insert_with(HashMap::new).insert(
        "model_reasoning_effort".to_string(),
        reasoning_effort
            .map(|effort| serde_json::Value::String(effort.to_string()))
            .unwrap_or(serde_json::Value::Null),
    );
}

/// Whether the stored run config still describes the projected model facts.
fn run_config_matches_projection(metadata: &ThreadMetadata) -> bool {
    metadata.run_config.as_ref().is_some_and(|run_config| {
        metadata.model.as_deref() == Some(run_config.model.as_str())
            && metadata.model_provider == run_config.model_provider
            && metadata.reasoning_effort == run_config.reasoning_effort
    })
}

pub(super) async fn persist_reconciled_thread_run_config(
    thread_store: &Arc<dyn ThreadStore>,
    metadata: &ThreadMetadata,
) -> Result<(), JSONRPCErrorError> {
    let patch = reconciled_run_config_patch(metadata);
    if patch.is_empty() {
        return Ok(());
    }
    thread_store
        .update_thread_metadata(thread_store::UpdateThreadMetadataParams {
            thread_id: metadata.id,
            patch,
            include_archived: true,
        })
        .await
        .map(|_| ())
        .map_err(|err| {
            internal_error(format!(
                "failed to reconcile persisted run config for thread {}: {err}",
                metadata.id
            ))
        })
}

/// Build the patch that writes a reconciled run config without deriving it.
fn reconciled_run_config_patch(metadata: &ThreadMetadata) -> StoreThreadMetadataPatch {
    // The reconciled projection is the newest model fact, but a run config only
    // records an explicit `thread/runConfig/set`, so the stored run config can
    // lag behind it. Writing that stale run config back through the default
    // patch would derive the model columns from it and undo the repair, so the
    // run config is rewritten in column-only mode: the store touches just that
    // column, and the model trio is repaired from the projection explicitly.
    let run_config = reconciled_run_config(metadata);
    let column_only = run_config.is_some();
    StoreThreadMetadataPatch {
        run_config,
        run_config_patch_mode: if column_only {
            StoreRunConfigPatchMode::RunConfigColumnOnly
        } else {
            StoreRunConfigPatchMode::DeriveModelColumns
        },
        // The projection is authoritative for the model columns on this path,
        // including a cleared `reasoning_effort`, which a bare `None` cannot
        // express in column-only mode.
        model_columns_authoritative: column_only,
        model: metadata.model.clone(),
        model_provider: Some(metadata.model_provider.clone()),
        reasoning_effort: metadata.reasoning_effort,
        ..Default::default()
    }
}

/// The stored run config, restated in terms of the reconciled model columns.
///
/// `service_tier` is not part of the projection, so it keeps the value the run
/// config already recorded. Returns `None` when the thread never had an
/// explicit run config, or when the projection has no model fact to repair it
/// with; callers then fall back to repairing just the model columns.
fn reconciled_run_config(metadata: &ThreadMetadata) -> Option<protocol::protocol::ThreadRunConfig> {
    let run_config = metadata.run_config.clone()?;
    if run_config_matches_projection(metadata) {
        return Some(run_config);
    }
    Some(protocol::protocol::ThreadRunConfig {
        model: metadata.model.clone()?,
        model_provider: metadata.model_provider.clone(),
        reasoning_effort: metadata.reasoning_effort,
        service_tier: run_config.service_tier,
    })
}

fn validate_dynamic_tools(tools: &[ApiDynamicToolSpec]) -> Result<(), String> {
    const DYNAMIC_TOOL_NAME_MAX_LEN: usize = 128;
    const DYNAMIC_TOOL_NAMESPACE_MAX_LEN: usize = 64;
    const DYNAMIC_TOOL_IDENTIFIER_PATTERN: &str = "^[a-zA-Z0-9_-]+$";
    const RESERVED_RESPONSES_NAMESPACES: &[&str] = &[
        "api_tool",
        "browser",
        "computer",
        "container",
        "file_search",
        "functions",
        "image_gen",
        "multi_tool_use",
        "python",
        "python_user_visible",
        "submodel_delegator",
        "terminal",
        "tool_search",
        "web",
    ];
    const RESERVED_HOST_NAMESPACES: &[&str] = &["codex_app"];

    fn escape_identifier_for_error(value: &str) -> String {
        value.escape_default().to_string()
    }

    fn validate_dynamic_tool_identifier(
        value: &str,
        label: &str,
        max_len: usize,
    ) -> Result<(), String> {
        if !value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        {
            return Err(format!(
                "{label} must match {DYNAMIC_TOOL_IDENTIFIER_PATTERN} to match Responses API: {}",
                escape_identifier_for_error(value),
            ));
        }
        if value.chars().count() > max_len {
            return Err(format!(
                "{label} must be at most {max_len} characters to match Responses API: {}",
                escape_identifier_for_error(value),
            ));
        }
        Ok(())
    }

    let mut seen = HashSet::new();
    for tool in tools {
        let name = tool.name.trim();
        if name.is_empty() {
            return Err("dynamic tool name must not be empty".to_string());
        }
        if name != tool.name {
            return Err(format!(
                "dynamic tool name has leading/trailing whitespace: {}",
                escape_identifier_for_error(&tool.name),
            ));
        }
        validate_dynamic_tool_identifier(name, "dynamic tool name", DYNAMIC_TOOL_NAME_MAX_LEN)?;
        if name == "mcp" || name.starts_with("mcp__") {
            return Err(format!("dynamic tool name is reserved: {name}"));
        }
        let namespace = tool.namespace.as_deref().map(str::trim);
        if let Some(namespace) = namespace {
            if namespace.is_empty() {
                return Err(format!(
                    "dynamic tool namespace must not be empty for {name}"
                ));
            }
            if Some(namespace) != tool.namespace.as_deref() {
                return Err(format!(
                    "dynamic tool namespace has leading/trailing whitespace for {name}: {namespace}",
                    name = escape_identifier_for_error(name),
                    namespace = escape_identifier_for_error(namespace),
                ));
            }
            validate_dynamic_tool_identifier(
                namespace,
                "dynamic tool namespace",
                DYNAMIC_TOOL_NAMESPACE_MAX_LEN,
            )?;
            if namespace == "mcp" || namespace.starts_with("mcp__") {
                return Err(format!(
                    "dynamic tool namespace is reserved for {name}: {namespace}"
                ));
            }
            if RESERVED_HOST_NAMESPACES.contains(&namespace) {
                return Err(format!(
                    "dynamic tool namespace is reserved by Morpheus for {name}: {namespace}",
                ));
            }
            if RESERVED_RESPONSES_NAMESPACES.contains(&namespace) {
                return Err(format!(
                    "dynamic tool namespace collides with a reserved Responses API namespace for {name}: {namespace}",
                ));
            }
        }
        if !seen.insert((namespace, name)) {
            if let Some(namespace) = namespace {
                return Err(format!(
                    "duplicate dynamic tool name in namespace {namespace}: {name}"
                ));
            }
            return Err(format!("duplicate dynamic tool name: {name}"));
        }
        if tool.defer_loading && namespace.is_none() {
            return Err(format!(
                "deferred dynamic tool must include a namespace: {name}"
            ));
        }

        if let Err(err) = tool_service_api::parse_tool_input_schema(&tool.input_schema) {
            return Err(format!(
                "dynamic tool input schema is not supported for {name}: {err}"
            ));
        }
    }
    Ok(())
}

#[derive(Clone)]
pub(crate) struct ThreadRequestProcessor {
    pub(super) native_thread_creation: Arc<dyn NativeThreadCreationRuntime>,
    pub(super) external_thread_runtime: Arc<dyn thread_service_api::ExternalThreadRuntime>,
    pub(super) thread_provider_catalog: Arc<dyn thread_service_api::ThreadProviderCatalogRuntime>,
    pub(super) environment_runtime: Arc<dyn NativeThreadEnvironmentRuntime>,
    pub(super) live_thread_listener: Arc<dyn LiveThreadListenerRuntime>,
    pub(super) live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    pub(super) live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    pub(super) live_thread_skill_watch: Arc<dyn LiveThreadSkillWatchRuntime>,
    pub(super) live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    pub(super) live_thread_presentation: Arc<dyn thread_service_api::LiveThreadPresentationRuntime>,
    pub(super) live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    pub(super) live_thread_goal: Arc<dyn LiveThreadGoalRuntime>,
    pub(super) live_thread_elicitation: Arc<dyn LiveThreadElicitationRuntime>,
    pub(super) live_thread_turn: Arc<dyn LiveThreadTurnRuntime>,
    pub(super) persisted_thread_metadata_runtime: Arc<dyn PersistedThreadMetadataRuntime>,
    pub(super) thread_agent_directory_runtime:
        Arc<dyn thread_service_api::ThreadAgentDirectoryRuntime>,
    pub(super) thread_agent_deletion_runtime:
        Arc<dyn thread_service_api::ThreadAgentDeletionRuntime>,
    pub(super) persisted_thread_provider_facts_runtime:
        Arc<dyn thread_service_api::PersistedThreadProviderFactsRuntime>,
    pub(super) thread_lifecycle_runtime: Arc<dyn thread_service_api::ThreadLifecycleRuntime>,
    pub(super) outgoing: Arc<OutgoingMessageSender>,
    pub(super) arg0_paths: Arg0DispatchPaths,
    pub(super) config: Arc<Config>,
    pub(super) config_manager: ConfigManager,
    pub(super) thread_store: Arc<dyn ThreadStore>,
    pub(super) pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    pub(super) thread_state_manager: ThreadStateManager,
    pub(super) thread_watch_manager: ThreadWatchManager,
    pub(super) thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
    pub(super) thread_goal_processor: ThreadGoalRequestProcessor,
    pub(super) state_db: Option<StateDbHandle>,
    pub(super) skills_watcher: Arc<SkillsWatcher>,
    pub(super) background_tasks: TaskTracker,
}

impl ThreadRequestProcessor {
    #[cfg(test)]
    pub(crate) fn watch_manager_for_tests(&self) -> ThreadWatchManager {
        self.thread_watch_manager.clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        thread_service: Arc<ThreadService>,
        outgoing: Arc<OutgoingMessageSender>,
        arg0_paths: Arg0DispatchPaths,
        config: Arc<Config>,
        config_manager: ConfigManager,
        thread_store: Arc<dyn ThreadStore>,
        pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
        thread_state_manager: ThreadStateManager,
        thread_watch_manager: ThreadWatchManager,
        thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
        thread_goal_processor: ThreadGoalRequestProcessor,
        state_db: Option<StateDbHandle>,
        skills_watcher: Arc<SkillsWatcher>,
    ) -> Self {
        Self {
            native_thread_creation: thread_service.clone(),
            external_thread_runtime: thread_service.clone(),
            thread_provider_catalog: thread_service.clone(),
            environment_runtime: thread_service.clone(),
            live_thread_listener: thread_service.clone(),
            live_thread_inspection: thread_service.clone(),
            live_thread_command: thread_service.clone(),
            live_thread_skill_watch: thread_service.clone(),
            live_thread_history: thread_service.clone(),
            live_thread_presentation: thread_service.clone(),
            live_thread_usage: thread_service.clone(),
            live_thread_goal: thread_service.clone(),
            live_thread_elicitation: thread_service.clone(),
            live_thread_turn: thread_service.clone(),
            persisted_thread_metadata_runtime: thread_service.clone(),
            thread_agent_directory_runtime: thread_service.clone(),
            thread_agent_deletion_runtime: thread_service.clone(),
            persisted_thread_provider_facts_runtime: thread_service.clone(),
            thread_lifecycle_runtime: thread_service,
            outgoing,
            arg0_paths,
            config,
            config_manager,
            thread_store,
            pending_thread_unloads,
            thread_state_manager,
            thread_watch_manager,
            thread_lifecycle_locks,
            thread_goal_processor,
            state_db,
            skills_watcher,
            background_tasks: TaskTracker::new(),
        }
    }

    fn default_thread_list_model_providers(&self) -> Vec<String> {
        let mut providers = vec![self.config.model_provider_id.clone()];
        for provider in self.thread_provider_catalog.list_thread_providers() {
            if provider.kind == thread_service_api::ThreadProviderRuntimeKind::ExternalCli
                && !providers.iter().any(|existing| existing == &provider.id)
            {
                providers.push(provider.id);
            }
        }
        providers
    }

    pub(crate) async fn thread_start(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        request_context: RequestContext,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_start_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
            request_context,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn thread_unsubscribe(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadUnsubscribeParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_unsubscribe_response_inner(params, request_id.connection_id)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_resume(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadResumeParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_resume_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn restore_active_event_subscription_threads_on_startup(&self) {
        self.restore_active_event_subscription_threads_on_startup_inner()
            .await;
    }

    pub(crate) async fn thread_fork(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadForkParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_fork_inner(
            request_id,
            params,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .map(|()| None)
    }

    pub(crate) async fn thread_archive(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadArchiveParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        match self.thread_archive_inner(params).await {
            Ok((response, archived_thread_ids)) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                for thread_id in archived_thread_ids {
                    self.outgoing
                        .send_server_notification(ServerNotification::ThreadArchived(
                            ThreadArchivedNotification { thread_id },
                        ))
                        .await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn agent_delete(
        &self,
        request_id: ConnectionRequestId,
        params: AgentDeleteParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let response = self.agent_delete_inner(params).await?;
        self.outgoing.send_response(request_id, response).await;
        Ok(None)
    }

    pub(crate) async fn thread_increment_elicitation(
        &self,
        params: ThreadIncrementElicitationParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_increment_elicitation_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_decrement_elicitation(
        &self,
        params: ThreadDecrementElicitationParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_decrement_elicitation_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the thread-state lock is held across the name-mutation round trip and its notification so the rename is serialized against concurrent reads of the same thread"
    )]
    pub(crate) async fn thread_set_name(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadSetNameParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let ThreadSetNameParams { thread_id, name } = params;
        let thread_id = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        let Some(name) = thread_service::util::normalize_thread_name(&name) else {
            return Err(invalid_request("thread name must not be empty"));
        };
        let _thread_lifecycle_guard = self.thread_lifecycle_locks.acquire(thread_id).await;
        let thread_state = self.thread_state_manager.thread_state(thread_id).await;
        let mut thread_state = thread_state.lock().await;
        match self
            .thread_set_name_response_inner(thread_id, name.clone())
            .await
        {
            Ok(response) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                if thread_state.reconcile_thread_name_projection(Some(name.clone())) {
                    self.outgoing
                        .send_server_notification(ServerNotification::ThreadNameUpdated(
                            ThreadNameUpdatedNotification {
                                thread_id: thread_id.to_string(),
                                thread_name: Some(name),
                            },
                        ))
                        .await;
                }
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn thread_metadata_update(
        &self,
        params: ThreadMetadataUpdateParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_metadata_update_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_memory_mode_set(
        &self,
        params: ThreadMemoryModeSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_memory_mode_set_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn memory_reset(
        &self,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.memory_reset_response_inner()
            .await
            .map(|response: MemoryResetResponse| Some(response.into()))
    }

    pub(crate) async fn thread_unarchive(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadUnarchiveParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        match self.thread_unarchive_inner(params).await {
            Ok((response, notification)) => {
                self.outgoing
                    .send_response(request_id.clone(), response)
                    .await;
                self.outgoing
                    .send_server_notification(ServerNotification::ThreadUnarchived(notification))
                    .await;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    pub(crate) async fn thread_compact_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadCompactStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_compact_start_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_background_terminals_clean(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadBackgroundTerminalsCleanParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_background_terminals_clean_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_rollback(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRollbackParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_rollback_inner(request_id, params)
            .await
            .map(|()| None)
    }

    pub(crate) async fn thread_list(
        &self,
        params: ThreadListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let mut timings = ThreadListTimings::new();
        let result = self
            .thread_list_response_inner(params, &mut timings)
            .await
            .map(|response| Some(response.into()));
        // Only emit when the shared phase gate is on (same gate thread/read
        // uses) so a normal install never pays for the timing clocks.
        if timings.trace_enabled {
            tracing::info!(
                target: "app_server.performance",
                event = "thread_list_phases", rpc_method = "thread/list",
                store_ms = timings.store.map(|d| d.as_secs_f64() * 1000.0),
                project_ms = timings.project.map(|d| d.as_secs_f64() * 1000.0),
                git_info_ms = timings.git_info.map(|d| d.as_secs_f64() * 1000.0),
                restart_recovery_ms = timings.restart_recovery.map(|d| d.as_secs_f64() * 1000.0),
                restart_recovery_scanned_threads = timings.restart_recovery_scanned_threads,
                restart_recovery_cache_hits = timings.restart_recovery_cache_hits,
                failed = result.is_err(),
                "thread list handler phase timings"
            );
        }
        result
    }

    pub(crate) async fn thread_loaded_list(
        &self,
        params: ThreadLoadedListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_loaded_list_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_read(
        &self,
        params: ThreadReadParams,
        connection_id: ConnectionId,
        queue_wait: std::time::Duration,
        info_budget: &crate::message_processor::ThreadReadInfoBudget,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let started = std::time::Instant::now();
        let thread_id = protocol::ThreadId::from_string(&params.thread_id)
            .ok().map(|id| id.to_string());
        let include_turns = params.include_turns;
        let mut phases = ThreadReadTimings {
            // The only gate check for this request: every full-resume bucket
            // reads its clock solely when this is true.
            trace_enabled: model_service::performance_timings_enabled(),
            ..ThreadReadTimings::default()
        };
        let result = self.thread_read_response_inner(params, connection_id, &mut phases).await;
        phases.assert_auto_resume_decomposition();
        phases.assert_projection_decomposition();
        phases.assert_spawn_thread_decomposition();
        phases.assert_lifecycle_overlay_decomposition();
        let handler_ms = started.elapsed().as_secs_f64() * 1000.0;
        let queue_wait_ms = queue_wait.as_secs_f64() * 1000.0;
        macro_rules! summary {
            ($level:expr) => {
                tracing::event!(
                    target: "app_server.performance", $level,
                    event = "thread_read_completed", rpc_method = "thread/read",
                    thread_id = thread_id.as_deref(), include_turns, queue_wait_ms, handler_ms,
                    total_to_handler_complete_ms = handler_ms + queue_wait_ms,
                    auto_resume_ms = phases.auto_resume.map(|d| d.as_secs_f64() * 1000.0),
                    resume_lock_wait_ms = phases.resume_lock_wait.map(|d| d.as_secs_f64() * 1000.0),
                    resume_body_ms = phases.resume_body.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `auto_resume_ms`; `None` records no field.
                    resume_state_db_get_ms =
                        phases.resume_state_db_get.map(|d| d.as_secs_f64() * 1000.0),
                    resume_subscriptions_ms =
                        phases.resume_subscriptions.map(|d| d.as_secs_f64() * 1000.0),
                    resume_config_load_ms =
                        phases.resume_config_load.map(|d| d.as_secs_f64() * 1000.0),
                    resume_apply_live_ms =
                        phases.resume_apply_live.map(|d| d.as_secs_f64() * 1000.0),
                    resume_persist_reconciled_ms =
                        phases.resume_persist_reconciled.map(|d| d.as_secs_f64() * 1000.0),
                    resume_projected_read_ms =
                        phases.resume_projected_read.map(|d| d.as_secs_f64() * 1000.0),
                    resume_live_config_refresh_ms =
                        phases.resume_live_config_refresh.map(|d| d.as_secs_f64() * 1000.0),
                    resume_owner_recheck_ms =
                        phases.resume_owner_recheck.map(|d| d.as_secs_f64() * 1000.0),
                    // Cold full-resume buckets. Emitted only for the
                    // non-projected path; `None` records no field.
                    resume_full_store_read_ms =
                        phases.resume_full_store_read.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_state_db_ms =
                        phases.resume_full_state_db.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_subscriptions_ms =
                        phases.resume_full_subscriptions.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_config_load_ms =
                        phases.resume_full_config_load.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_restore_ms =
                        phases.resume_full_restore.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_snapshot_ms =
                        phases.resume_full_snapshot.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_build_thread_ms =
                        phases.resume_full_build_thread.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `resume_full_restore_ms`, filled by the thread
                    // service; `None` when tracing is off or the short-circuit
                    // probe returned an already-live thread.
                    resume_restore_preamble_ms =
                        phases.resume_restore_preamble.map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_probe_ms =
                        phases.resume_restore_probe.map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_prepare_ms =
                        phases.resume_restore_prepare.map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_agent_path_ms =
                        phases.resume_restore_agent_path.map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_ms =
                        phases.resume_restore_spawn_thread.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `resume_restore_spawn_thread_ms`, from the
                    // thread service; they tile the wrapper around `Codex::spawn`.
                    resume_restore_spawn_thread_permit_ms = phases
                        .resume_restore_spawn_thread_permit
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_live_ms = phases
                        .resume_restore_spawn_thread_live
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_env_ms = phases
                        .resume_restore_spawn_thread_env
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_codex_spawn_ms = phases
                        .resume_restore_spawn_thread_codex_spawn
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_finalize_ms = phases
                        .resume_restore_spawn_thread_finalize
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_thread_lifecycle_ms = phases
                        .resume_restore_spawn_thread_lifecycle
                        .map(|d| d.as_secs_f64() * 1000.0),
                    resume_restore_spawn_id = phases.resume_restore_spawn_id.as_deref(),
                    resume_restore_persist_metadata_ms =
                        phases.resume_restore_persist_metadata.map(|d| d.as_secs_f64() * 1000.0),
                    resume_full_live_before = phases.resume_full_live_before,
                    listener_ms = phases.listener.map(|d| d.as_secs_f64() * 1000.0),
                    view_ms = phases.view.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `view_ms` for the cold persisted path; `None`
                    // on the live path or when tracing is off.
                    view_store_read_ms =
                        phases.view_store_read.map(|d| d.as_secs_f64() * 1000.0),
                    view_thread_from_stored_ms =
                        phases.view_thread_from_stored.map(|d| d.as_secs_f64() * 1000.0),
                    view_subscriptions_ms =
                        phases.view_subscriptions.map(|d| d.as_secs_f64() * 1000.0),
                    view_recover_compaction_ms =
                        phases.view_recover_compaction.map(|d| d.as_secs_f64() * 1000.0),
                    view_populate_turns_ms =
                        phases.view_populate_turns.map(|d| d.as_secs_f64() * 1000.0),
                    view_projection_ms =
                        phases.view_projection.map(|d| d.as_secs_f64() * 1000.0),
                    view_build_turns_ms =
                        phases.view_build_turns.map(|d| d.as_secs_f64() * 1000.0),
                    view_merge_tools_ms =
                        phases.view_merge_tools.map(|d| d.as_secs_f64() * 1000.0),
                    view_runtime_activity_ms =
                        phases.view_runtime_activity.map(|d| d.as_secs_f64() * 1000.0),
                    view_prune_ms = phases.view_prune.map(|d| d.as_secs_f64() * 1000.0),
                    view_place_init_ms =
                        phases.view_place_init.map(|d| d.as_secs_f64() * 1000.0),
                    view_restore_facts_ms =
                        phases.view_restore_facts.map(|d| d.as_secs_f64() * 1000.0),
                    view_lifecycle_overlay_ms =
                        phases.view_lifecycle_overlay.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `view_lifecycle_overlay_ms`; `None` when
                    // tracing is off or the overlay short-circuited cold.
                    view_overlay_is_loaded_ms = phases
                        .view_overlay_is_loaded
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_overlay_agent_status_ms = phases
                        .view_overlay_agent_status
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_overlay_runtime_status_ms = phases
                        .view_overlay_runtime_status
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_overlay_watch_status_ms = phases
                        .view_overlay_watch_status
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_overlay_active_turn_ms = phases
                        .view_overlay_active_turn
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_overlay_set_status_ms = phases
                        .view_overlay_set_status
                        .map(|d| d.as_secs_f64() * 1000.0),
                    view_reconcile_commands_ms =
                        phases.view_reconcile_commands.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `view_ms` for the live runtime-projection
                    // path; `None` on the cold persisted path or when tracing
                    // is off.
                    view_live_display_snapshot_ms =
                        phases.view_live_display_snapshot.map(|d| d.as_secs_f64() * 1000.0),
                    view_legacy_upgrade_probe_ms =
                        phases.view_legacy_upgrade_probe.map(|d| d.as_secs_f64() * 1000.0),
                    view_materialize_items_ms =
                        phases.view_materialize_items.map(|d| d.as_secs_f64() * 1000.0),
                    view_project_snapshots_ms =
                        phases.view_project_snapshots.map(|d| d.as_secs_f64() * 1000.0),
                    view_effective_init_context_ms =
                        phases.view_effective_init_context.map(|d| d.as_secs_f64() * 1000.0),
                    // Sub-laps of `view_project_snapshots_ms` for the live
                    // runtime-projection builder; `None` off the live path or
                    // when tracing is off.
                    view_proj_build_thread_ms =
                        phases.view_proj_build_thread.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_presentation_ms =
                        phases.view_proj_presentation.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_stats_ms =
                        phases.view_proj_stats.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_subscriptions_ms =
                        phases.view_proj_subscriptions.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_turns_ms =
                        phases.view_proj_turns.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_active_commands_ms =
                        phases.view_proj_active_commands.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_turns_copy_ms =
                        phases.view_proj_turns_copy.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_turns_clear_ms =
                        phases.view_proj_turns_clear.map(|d| d.as_secs_f64() * 1000.0),
                    view_proj_turns_cache_hit = phases.view_proj_turns_cache_hit,
                    persisted_history_ms = phases.persisted_history.map(|d| d.as_secs_f64() * 1000.0),
                    projected_resume_applied = phases.projected_resume_applied,
                    failed = result.is_err(),
                    "thread read handler complete before response enqueue"
                );
            };
        }
        // Slow reads bypass the budget and always reach the log; routine reads
        // are INFO only while the connection budget allows. Only the routine
        // branch may consume a slot.
        let total_ms = handler_ms + queue_wait_ms;
        let failed = result.is_err();
        let budget_allows_info = !failed && total_ms < 200.0 && info_budget.try_acquire();
        match crate::message_processor::thread_read_log_level(total_ms, failed, budget_allows_info)
        {
            Some(tracing::Level::WARN) => {
                summary!(tracing::Level::WARN);
            }
            Some(_) => {
                summary!(tracing::Level::INFO);
            }
            None => {}
        }
        result.map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_run_config_set(
        &self,
        params: ThreadRunConfigSetParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        self.live_thread_turn
            .update_live_thread_run_config(thread_id, params.run_config.clone())
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!("failed to update thread run config: {err}")),
            })?;
        Ok(Some(
            ThreadRunConfigSetResponse {
                run_config: params.run_config,
            }
            .into(),
        ))
    }

    pub(crate) async fn thread_turns_list(
        &self,
        params: ThreadTurnsListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_turns_list_response_inner(params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_turns_items_list(
        &self,
        _params: ThreadTurnsItemsListParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        Err(method_not_found(
            "thread/turns/items/list is not supported yet",
        ))
    }

    pub(crate) async fn thread_shell_command(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadShellCommandParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_shell_command_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    pub(crate) async fn thread_approve_guardian_denied_action(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadApproveGuardianDeniedActionParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_approve_guardian_denied_action_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }
}

#[cfg(test)]
#[path = "thread_processor_tests.rs"]
mod thread_processor_tests;
