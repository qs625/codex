use crate::AgentDeletionAdmission;
use crate::AgentDeletionState;
use crate::Anchor;
use crate::LogEntry;
use crate::Phase2JobClaimOutcome;
use crate::RemoteControlEnrollmentRecord;
use crate::SortDirection;
use crate::SortKey;
use crate::Stage1JobClaim;
use crate::Stage1Output;
use crate::Stage1StartupClaimParams;
use crate::ThreadGoal;
use crate::ThreadGoalAccountingMode;
use crate::ThreadGoalAccountingOutcome;
use crate::ThreadGoalStatus;
use crate::ThreadGoalUpdate;
use crate::ThreadMetadata;
use crate::ThreadMetadataAtomicWrite;
use crate::ThreadMetadataBuilder;
use crate::ThreadsPage;
use chrono::DateTime;
use chrono::Utc;
use protocol::ThreadId;
use protocol::dynamic_tools::DynamicToolSpec;
use protocol::protocol::RolloutItem;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSkill;
use protocol::subscriptions::PersistedSubscription;
use std::future::Future;
use std::path::Path;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

pub type StateApiFuture<'a, T> = Pin<Box<dyn Future<Output = anyhow::Result<T>> + Send + 'a>>;

/// Thread metadata and spawn-edge capability required by core.
///
/// Implementations own their storage and consistency model. Callers should treat
/// this as a narrow runtime boundary, not as permission to depend on the full
/// state database implementation.
pub trait ThreadStateRuntime: Send + Sync {
    /// Whether a discarded live-writer history read may omit its `get_thread`
    /// and `get_thread_skills` overlays without losing backend effects.
    fn can_omit_discarded_live_history_overlays(&self) -> bool {
        false
    }

    fn get_thread(&self, thread_id: ThreadId) -> StateApiFuture<'_, Option<ThreadMetadata>>;

    /// Batch variant of [`Self::get_thread`].
    ///
    /// Returns the metadata rows that exist; ids with no stored row are
    /// omitted. A row that cannot be decoded is logged and skipped so one
    /// corrupt row cannot hide the rest of the batch.
    fn get_threads<'a>(
        &'a self,
        thread_ids: &'a [ThreadId],
    ) -> StateApiFuture<'a, Vec<ThreadMetadata>>;

    fn insert_thread_if_absent(&self, metadata: ThreadMetadata) -> StateApiFuture<'_, bool>;

    fn get_dynamic_tools(
        &self,
        thread_id: ThreadId,
    ) -> StateApiFuture<'_, Option<Vec<DynamicToolSpec>>>;

    fn get_thread_memory_mode(&self, thread_id: ThreadId) -> StateApiFuture<'_, Option<String>>;

    fn get_thread_subscriptions(
        &self,
        thread_id: ThreadId,
    ) -> StateApiFuture<'_, Option<Vec<PersistedSubscription>>>;

    fn list_thread_subscription_states(&self) -> StateApiFuture<'_, Vec<(ThreadId, bool)>>;

    fn mark_thread_memory_mode_polluted(&self, thread_id: ThreadId) -> StateApiFuture<'_, ()>;

    fn find_rollout_path_by_id(
        &self,
        thread_id: ThreadId,
        archived_only: Option<bool>,
    ) -> StateApiFuture<'_, Option<PathBuf>>;

    fn find_thread_by_exact_title<'a>(
        &'a self,
        title: &'a str,
        allowed_sources: &'a [String],
        model_providers: Option<&'a [String]>,
        archived_only: bool,
        cwd: Option<&'a Path>,
    ) -> StateApiFuture<'a, Option<ThreadMetadata>>;

    #[allow(clippy::too_many_arguments)]
    fn list_threads<'a>(
        &'a self,
        page_size: usize,
        archived_only: bool,
        allowed_sources: &'a [String],
        model_providers: Option<&'a [String]>,
        cwd_filters: Option<&'a [PathBuf]>,
        anchor: Option<&'a Anchor>,
        sort_key: SortKey,
        sort_direction: SortDirection,
        search_term: Option<&'a str>,
    ) -> StateApiFuture<'a, ThreadsPage>;

    fn list_thread_ids<'a>(
        &'a self,
        limit: usize,
        anchor: Option<&'a Anchor>,
        sort_key: SortKey,
        allowed_sources: &'a [String],
        model_providers: Option<&'a [String]>,
        archived_only: bool,
    ) -> StateApiFuture<'a, Vec<ThreadId>>;

    fn upsert_thread<'a>(&'a self, metadata: &'a ThreadMetadata) -> StateApiFuture<'a, ()>;

    /// Update only the rollout path when it changed, without rewriting the rest
    /// of the row. This avoids a read-modify-write race under concurrent SQLite
    /// writers.
    fn update_thread_rollout_path<'a>(
        &'a self,
        thread_id: ThreadId,
        rollout_path: &'a std::path::Path,
    ) -> StateApiFuture<'a, ()>;

    /// Atomically read the current metadata, apply `update`, and upsert the
    /// result in a single IMMEDIATE transaction.
    fn update_thread_metadata_atomic<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<dyn FnOnce(Option<ThreadMetadata>) -> ThreadMetadata + Send + 'a>,
    ) -> StateApiFuture<'a, ()>;

    /// Atomically read the current metadata, apply `update`, upsert the
    /// result, and write the supplied follow-up rows in the same IMMEDIATE
    /// transaction.
    ///
    /// `memory_mode`, `dynamic_tools`, and `skills` follow patch presence
    /// semantics: `None` leaves the stored value untouched. The whole batch is
    /// one transaction, so a failure in any follow-up row rolls the metadata
    /// upsert back instead of leaving a partially updated thread.
    fn update_thread_metadata_atomic_with_followups<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<dyn FnOnce(Option<ThreadMetadata>) -> ThreadMetadata + Send + 'a>,
        memory_mode: Option<&'a str>,
        dynamic_tools: Option<&'a [DynamicToolSpec]>,
        skills: Option<&'a [ThreadSkill]>,
    ) -> StateApiFuture<'a, ()>;

    /// Atomically read the current metadata and apply `update` in a single
    /// IMMEDIATE transaction. `update` receives the current row (if any) and
    /// returns `Some(metadata)` to upsert or `None` to skip the write.
    fn update_thread_metadata_atomic_if<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<dyn FnOnce(Option<ThreadMetadata>) -> Option<ThreadMetadata> + Send + 'a>,
    ) -> StateApiFuture<'a, ThreadMetadataAtomicWrite>;

    /// Atomically read the current metadata, apply `update`, upsert the
    /// result, and write `memory_mode` in a single IMMEDIATE transaction.
    fn update_thread_metadata_atomic_if_with_memory_mode<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<dyn FnOnce(Option<ThreadMetadata>) -> Option<ThreadMetadata> + Send + 'a>,
        memory_mode: &'a str,
    ) -> StateApiFuture<'a, ThreadMetadataAtomicWrite>;

    fn mark_archived<'a>(
        &'a self,
        thread_id: ThreadId,
        rollout_path: &'a std::path::Path,
        archived_at: DateTime<Utc>,
    ) -> StateApiFuture<'a, ()>;

    fn mark_unarchived<'a>(
        &'a self,
        thread_id: ThreadId,
        rollout_path: &'a std::path::Path,
    ) -> StateApiFuture<'a, ()>;

    fn delete_thread(&self, thread_id: ThreadId) -> StateApiFuture<'_, u64>;

    fn delete_thread_subtree<'a>(&'a self, thread_ids: &'a [ThreadId]) -> StateApiFuture<'a, u64>;

    fn get_agent_deletion_state(
        &self,
        thread_id: ThreadId,
    ) -> StateApiFuture<'_, Option<AgentDeletionState>>;

    fn begin_agent_subtree_deletion<'a>(
        &'a self,
        thread_ids: &'a [ThreadId],
    ) -> StateApiFuture<'a, AgentDeletionAdmission>;

    #[cfg(any(test, feature = "test-support"))]
    fn extend_agent_subtree_deletion<'a>(
        &'a self,
        claimed_thread_ids: &'a [ThreadId],
        expanded_thread_ids: &'a [ThreadId],
    ) -> StateApiFuture<'a, AgentDeletionAdmission>;

    fn set_agent_subtree_deletion_state<'a>(
        &'a self,
        thread_ids: &'a [ThreadId],
        state: AgentDeletionState,
    ) -> StateApiFuture<'a, ()>;

    fn clear_agent_subtree_deletion<'a>(
        &'a self,
        thread_ids: &'a [ThreadId],
    ) -> StateApiFuture<'a, ()>;

    fn persist_dynamic_tools<'a>(
        &'a self,
        thread_id: ThreadId,
        tools: Option<&'a [DynamicToolSpec]>,
    ) -> StateApiFuture<'a, ()>;

    fn get_thread_skills(
        &self,
        thread_id: ThreadId,
    ) -> StateApiFuture<'_, Option<Vec<ThreadSkill>>>;

    fn persist_thread_skills<'a>(
        &'a self,
        thread_id: ThreadId,
        skills: Option<&'a [ThreadSkill]>,
    ) -> StateApiFuture<'a, ()>;

    fn set_thread_memory_mode<'a>(
        &'a self,
        thread_id: ThreadId,
        memory_mode: &'a str,
    ) -> StateApiFuture<'a, bool>;

    fn update_thread_title<'a>(
        &'a self,
        thread_id: ThreadId,
        title: &'a str,
    ) -> StateApiFuture<'a, bool>;

    fn set_thread_title_if_absent<'a>(
        &'a self,
        thread_id: ThreadId,
        title: &'a str,
    ) -> StateApiFuture<'a, bool>;

    fn update_thread_git_info<'a>(
        &'a self,
        thread_id: ThreadId,
        git_sha: Option<Option<&'a str>>,
        git_branch: Option<Option<&'a str>>,
        git_origin_url: Option<Option<&'a str>>,
    ) -> StateApiFuture<'a, bool>;

    fn set_thread_status<'a>(
        &'a self,
        thread_id: ThreadId,
        status: Option<&'a ThreadLifecycleStatus>,
    ) -> StateApiFuture<'a, bool>;

    /// Settle a just-archived thread's lifecycle to a terminal status.
    ///
    /// Unfinished work becomes `interrupted`; a thread with no lifecycle fact
    /// becomes `completed` with no message; an already-terminal status is left
    /// untouched. Returns whether a row changed.
    fn settle_archived_thread_lifecycle(&self, thread_id: ThreadId) -> StateApiFuture<'_, bool>;

    fn apply_rollout_items<'a>(
        &'a self,
        builder: &'a ThreadMetadataBuilder,
        items: &'a [RolloutItem],
        new_thread_memory_mode: Option<&'a str>,
        updated_at_override: Option<DateTime<Utc>>,
    ) -> StateApiFuture<'a, ()>;

    fn touch_thread_updated_at(
        &self,
        thread_id: ThreadId,
        updated_at: DateTime<Utc>,
    ) -> StateApiFuture<'_, bool>;
}

/// Thread goal persistence capability required by core.
pub trait GoalStateRuntime: Send + Sync {
    fn get_thread_goal(&self, thread_id: ThreadId) -> StateApiFuture<'_, Option<ThreadGoal>>;

    fn replace_thread_goal<'a>(
        &'a self,
        thread_id: ThreadId,
        objective: &'a str,
        status: ThreadGoalStatus,
        token_budget: Option<i64>,
    ) -> StateApiFuture<'a, ThreadGoal>;

    fn insert_thread_goal<'a>(
        &'a self,
        thread_id: ThreadId,
        objective: &'a str,
        status: ThreadGoalStatus,
        token_budget: Option<i64>,
    ) -> StateApiFuture<'a, Option<ThreadGoal>>;

    fn update_thread_goal(
        &self,
        thread_id: ThreadId,
        update: ThreadGoalUpdate,
    ) -> StateApiFuture<'_, Option<ThreadGoal>>;

    fn pause_active_thread_goal(
        &self,
        thread_id: ThreadId,
    ) -> StateApiFuture<'_, Option<ThreadGoal>>;

    fn account_thread_goal_usage<'a>(
        &'a self,
        thread_id: ThreadId,
        time_delta_seconds: i64,
        token_delta: i64,
        mode: ThreadGoalAccountingMode,
        expected_goal_id: Option<&'a str>,
    ) -> StateApiFuture<'a, ThreadGoalAccountingOutcome>;

    fn delete_thread_goal(&self, thread_id: ThreadId) -> StateApiFuture<'_, bool>;
}

/// Memory state side effects required by core while processing model output.
pub trait MemoryStateRuntime: Send + Sync {
    fn prune_stage1_outputs_for_retention(
        &self,
        max_unused_days: i64,
        prune_batch_size: usize,
    ) -> StateApiFuture<'_, usize>;

    fn claim_stage1_jobs_for_startup<'a>(
        &'a self,
        current_thread_id: ThreadId,
        params: &'a Stage1StartupClaimParams,
    ) -> StateApiFuture<'a, Vec<Stage1JobClaim>>;

    fn mark_stage1_job_failed<'a>(
        &'a self,
        thread_id: ThreadId,
        ownership_token: &'a str,
        error_message: &'a str,
        retry_delay_seconds: i64,
    ) -> StateApiFuture<'a, bool>;

    fn mark_stage1_job_succeeded_no_output<'a>(
        &'a self,
        thread_id: ThreadId,
        ownership_token: &'a str,
    ) -> StateApiFuture<'a, bool>;

    fn mark_stage1_job_succeeded<'a>(
        &'a self,
        thread_id: ThreadId,
        ownership_token: &'a str,
        source_updated_at: i64,
        raw_memory: &'a str,
        rollout_summary: &'a str,
        rollout_slug: Option<&'a str>,
    ) -> StateApiFuture<'a, bool>;

    fn get_phase2_input_selection(
        &self,
        max_raw_memories: usize,
        max_unused_days: i64,
    ) -> StateApiFuture<'_, Vec<Stage1Output>>;

    fn try_claim_global_phase2_job(
        &self,
        current_thread_id: ThreadId,
        lease_seconds: i64,
    ) -> StateApiFuture<'_, Phase2JobClaimOutcome>;

    fn mark_global_phase2_job_failed<'a>(
        &'a self,
        ownership_token: &'a str,
        error_message: &'a str,
        retry_delay_seconds: i64,
    ) -> StateApiFuture<'a, bool>;

    fn mark_global_phase2_job_failed_if_unowned<'a>(
        &'a self,
        ownership_token: &'a str,
        error_message: &'a str,
        retry_delay_seconds: i64,
    ) -> StateApiFuture<'a, bool>;

    fn mark_global_phase2_job_succeeded<'a>(
        &'a self,
        ownership_token: &'a str,
        completion_watermark: i64,
        selected_outputs: &'a [Stage1Output],
    ) -> StateApiFuture<'a, bool>;

    fn heartbeat_global_phase2_job<'a>(
        &'a self,
        ownership_token: &'a str,
        lease_seconds: i64,
    ) -> StateApiFuture<'a, bool>;

    fn record_stage1_output_usage<'a>(
        &'a self,
        thread_ids: &'a [ThreadId],
    ) -> StateApiFuture<'a, usize>;

    fn clear_memory_data(&self) -> StateApiFuture<'_, ()>;

    fn query_feedback_logs_for_threads<'a>(
        &'a self,
        thread_ids: &'a [&'a str],
    ) -> StateApiFuture<'a, Vec<u8>>;
}

pub trait LogStateRuntime: Send + Sync {
    fn insert_logs<'a>(&'a self, entries: &'a [LogEntry]) -> StateApiFuture<'a, ()>;
}

pub trait RemoteControlStateRuntime: Send + Sync {
    fn get_remote_control_enrollment<'a>(
        &'a self,
        websocket_url: &'a str,
        account_id: &'a str,
        app_server_client_name: Option<&'a str>,
    ) -> StateApiFuture<'a, Option<RemoteControlEnrollmentRecord>>;

    fn upsert_remote_control_enrollment<'a>(
        &'a self,
        enrollment: &'a RemoteControlEnrollmentRecord,
    ) -> StateApiFuture<'a, ()>;

    fn delete_remote_control_enrollment<'a>(
        &'a self,
        websocket_url: &'a str,
        account_id: &'a str,
        app_server_client_name: Option<&'a str>,
    ) -> StateApiFuture<'a, u64>;
}

/// Core-facing state runtime facade.
pub trait StateDbRuntime:
    ThreadStateRuntime
    + GoalStateRuntime
    + MemoryStateRuntime
    + LogStateRuntime
    + RemoteControlStateRuntime
{
}

impl<T> StateDbRuntime for T where
    T: ThreadStateRuntime
        + GoalStateRuntime
        + MemoryStateRuntime
        + LogStateRuntime
        + RemoteControlStateRuntime
{
}

pub type SharedStateDbRuntime = Arc<dyn StateDbRuntime>;
