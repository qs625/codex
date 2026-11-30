//! Thread-owned goal runtime state integration.
//!
//! Goal domain mutation semantics live in owner crates such as `goal-service`,
//! `codex-agent-runtime`, and `state-api`. This module only owns the
//! thread-side runtime responsibilities: accounting, continuation scheduling,
//! typed event emission after external mutations, and post-turn state
//! selection.

use crate::PendingInputItem;
use crate::config::Config;
use crate::session::session::Session;
use crate::session::turn_context::TurnContext;
use crate::state::ActiveTurn;
use crate::state::TurnState;
use crate::state_db_bridge::insert_thread_metadata_if_absent;
use crate::tasks::RegularTask;
use anyhow::Context;
use chrono::DateTime;
use chrono::Utc;
use codex_agent_runtime::BudgetLimitSteering;
use codex_agent_runtime::ExternalGoalStatusAction;
use codex_agent_runtime::GoalPromptKind;
use codex_agent_runtime::GoalPromptTemplate;
use codex_agent_runtime::TerminalMetricEmission;
use codex_agent_runtime::ThreadPostTurnInputs;
use codex_agent_runtime::ThreadPostTurnState;
use codex_agent_runtime::external_goal_mutation_plan;
use codex_agent_runtime::goal_budget_limit_steering_item;
use codex_agent_runtime::goal_continuation_input_item;
use codex_agent_runtime::goal_objective_updated_steering_item;
use codex_agent_runtime::select_thread_post_turn_state;
use codex_agent_runtime::should_ignore_goal_for_mode;
use codex_file_system::LOCAL_FS;
use codex_features::Feature;
use codex_utils_absolute_path::AbsolutePathBuf;
use metrics_api::GOAL_BUDGET_LIMITED_METRIC;
use metrics_api::GOAL_COMPLETED_METRIC;
use metrics_api::GOAL_CREATED_METRIC;
use metrics_api::GOAL_DURATION_SECONDS_METRIC;
use metrics_api::GOAL_TOKEN_COUNT_METRIC;
use protocol::models::ResponseInputItem;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::ThreadGoal;
use protocol::protocol::ThreadGoalUpdatedEvent;
use protocol::protocol::TokenUsage;
use protocol::protocol::TurnAbortReason;
use state_api::ExternalGoalSet;
use state_api::SharedStateDbRuntime;
use state_api::ThreadGoalTurnAccountingSnapshot as GoalTurnAccountingSnapshot;
use state_api::protocol_goal_from_state;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::Mutex;

struct GoalContinuationCandidate {
    goal_id: String,
    items: Vec<ResponseInputItem>,
}

/// Filesystem locations consulted when resolving goal prompt overrides.
pub(crate) struct GoalPromptLocations {
    pub(crate) cwd: AbsolutePathBuf,
    pub(crate) codex_home: AbsolutePathBuf,
    pub(crate) explicit_dir: Option<AbsolutePathBuf>,
}

impl Session {
    /// Resolve the on-disk override for one goal trigger prompt.
    ///
    /// Returns `Ok(None)` when no workspace or user file exists (or it is
    /// empty), so the caller falls back to the embedded default. A file that
    /// exists but cannot be read or parsed is an error: silently reverting to
    /// the built-in prompt would hide a user's broken customization.
    async fn goal_prompt_override(
        &self,
        kind: GoalPromptKind,
    ) -> anyhow::Result<Option<GoalPromptTemplate>> {
        let locations = self.goal_prompt_locations().await;
        let resolved = Config::resolve_goal_prompt_dir(
            LOCAL_FS.as_ref(),
            kind.file_name(),
            locations.explicit_dir.as_ref(),
            Some(&locations.cwd),
            &locations.codex_home,
        )
        .await?;
        let Some((prompt, _source)) = resolved else {
            return Ok(None);
        };
        Ok(Some(GoalPromptTemplate::parse(kind, &prompt)?))
    }

    /// Build the steering input for `kind`, honouring any on-disk override.
    async fn goal_steering_item(
        &self,
        kind: GoalPromptKind,
        goal: &ThreadGoal,
    ) -> anyhow::Result<ResponseInputItem> {
        let custom = self.goal_prompt_override(kind).await?;
        let item = match kind {
            GoalPromptKind::Continuation => {
                goal_continuation_input_item(goal, custom.as_ref())?
            }
            GoalPromptKind::BudgetLimit => {
                goal_budget_limit_steering_item(goal, custom.as_ref())?
            }
            GoalPromptKind::ObjectiveUpdated => {
                goal_objective_updated_steering_item(goal, custom.as_ref())?
            }
        };
        Ok(item)
    }

    /// Preserve the same admission boundary as hook-inspectable steering, while
    /// retaining the producer's identity until the input is actually recorded.
    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and pending input admission must remain atomic"
    )]
    async fn inject_goal_context(&self, item: ResponseInputItem) -> Result<(), ResponseInputItem> {
        let mut active = self.active_turn.lock().await;
        let Some(active_turn) = active.as_mut() else {
            return Err(item);
        };
        let mut turn_state = active_turn.turn_state.lock().await;
        if active_turn.tasks.is_empty() || !turn_state.accepts_async_input_for_current_turn() {
            return Err(item);
        }
        turn_state.push_pending_input(PendingInputItem::GoalContext(item.into()));
        self.note_thread_wait_event(crate::session::session::ThreadWaitSource::AsyncInput);
        Ok(())
    }

    pub(crate) async fn apply_external_thread_goal_status(
        self: &Arc<Self>,
        external_set: ExternalGoalSet,
    ) {
        let ExternalGoalSet {
            goal,
            previous_status,
        } = external_set;
        let plan = external_goal_mutation_plan(previous_status, &goal);
        if plan.emit_created_metric {
            self.emit_goal_created_metric();
        }
        self.emit_goal_terminal_metrics_if_status_changed(
            plan.previous_status_for_terminal_metrics,
            &goal,
        );
        let goal_for_steering = matches!(
            plan.status_action,
            ExternalGoalStatusAction::Active {
                objective_changed: true
            }
        )
        .then(|| protocol_goal_from_state(goal.clone()));
        let goal_id = goal.goal_id;
        match plan.status_action {
            ExternalGoalStatusAction::Active { .. } => {
                let turn_id = self
                    .active_turn_context()
                    .await
                    .map(|turn_context| turn_context.sub_id.clone());
                let current_token_usage = self.total_token_usage().await.unwrap_or_default();
                self.mark_active_goal_accounting(goal_id, turn_id, current_token_usage)
                    .await;
                if let Some(goal) = goal_for_steering {
                    match self
                        .goal_steering_item(GoalPromptKind::ObjectiveUpdated, &goal)
                        .await
                    {
                        Ok(item) => {
                            if self
                                .inject_goal_context(item)
                                .await
                                .is_err()
                            {
                                tracing::debug!(
                                    "skipping objective-updated goal steering because no turn is active"
                                );
                            }
                        }
                        Err(err) => {
                            tracing::warn!("skipping objective-updated goal steering: {err}")
                        }
                    }
                }
                self.maybe_continue_goal_if_idle_runtime().await;
            }
            ExternalGoalStatusAction::BudgetLimited {
                clear_if_no_active_turn,
            } => {
                if clear_if_no_active_turn && self.active_turn_context().await.is_none() {
                    self.clear_stopped_thread_goal_runtime_state().await;
                }
            }
            ExternalGoalStatusAction::Stopped {
                clear_runtime_state,
            } => {
                if clear_runtime_state {
                    self.clear_stopped_thread_goal_runtime_state().await;
                }
            }
        }
    }

    pub(crate) async fn clear_stopped_thread_goal_runtime_state(&self) {
        *self.goal_runtime.budget_limit_reported_goal_id.lock().await = None;
        let mut accounting = self.goal_runtime.accounting.lock().await;
        if let Some(turn) = accounting.turn.as_mut() {
            turn.clear_active_goal();
        }
        accounting.wall_clock.clear_active_goal();
    }

    async fn clear_active_goal_accounting(&self, turn_context: &TurnContext) {
        let mut accounting = self.goal_runtime.accounting.lock().await;
        if let Some(turn) = accounting.turn.as_mut()
            && turn.turn_id == turn_context.sub_id
        {
            turn.clear_active_goal();
        }
        accounting.wall_clock.clear_active_goal();
    }

    async fn mark_active_goal_accounting(
        &self,
        goal_id: String,
        turn_id: Option<String>,
        token_usage: TokenUsage,
    ) {
        let mut accounting = self.goal_runtime.accounting.lock().await;
        if let Some(turn_id) = turn_id {
            match accounting.turn.as_mut() {
                Some(turn) if turn.turn_id == turn_id => {
                    turn.reset_baseline(token_usage);
                    turn.mark_active_goal(goal_id.clone());
                }
                _ => {
                    let mut turn = GoalTurnAccountingSnapshot::new(turn_id, token_usage);
                    turn.mark_active_goal(goal_id.clone());
                    accounting.turn = Some(turn);
                }
            }
        }
        accounting.wall_clock.mark_active_goal(goal_id);
    }

    fn emit_goal_created_metric(&self) {
        self.services
            .session_telemetry
            .counter(GOAL_CREATED_METRIC, /*inc*/ 1, &[]);
    }

    fn emit_goal_terminal_metrics_if_status_changed(
        &self,
        previous_status: Option<state_api::ThreadGoalStatus>,
        goal: &state_api::ThreadGoal,
    ) {
        if previous_status == Some(goal.status) {
            return;
        }

        let counter = match goal.status {
            state_api::ThreadGoalStatus::BudgetLimited => GOAL_BUDGET_LIMITED_METRIC,
            state_api::ThreadGoalStatus::Complete => GOAL_COMPLETED_METRIC,
            state_api::ThreadGoalStatus::Active | state_api::ThreadGoalStatus::Paused => {
                return;
            }
        };
        let status_tag = [("status", goal.status.as_str())];
        self.services
            .session_telemetry
            .counter(counter, /*inc*/ 1, &[]);
        self.services.session_telemetry.histogram(
            GOAL_TOKEN_COUNT_METRIC,
            goal.tokens_used,
            &status_tag,
        );
        self.services.session_telemetry.histogram(
            GOAL_DURATION_SECONDS_METRIC,
            goal.time_used_seconds,
            &status_tag,
        );
    }

    async fn current_goal_status_for_metrics(
        &self,
        state_db: &SharedStateDbRuntime,
        expected_goal_id: Option<&str>,
    ) -> anyhow::Result<Option<state_api::ThreadGoalStatus>> {
        let goal = state_db.get_thread_goal(self.conversation_id).await?;
        Ok(goal.and_then(|goal| {
            expected_goal_id
                .is_none_or(|expected_goal_id| goal.goal_id == expected_goal_id)
                .then_some(goal.status)
        }))
    }

    async fn active_turn_context(&self) -> Option<Arc<TurnContext>> {
        let active = self.active_turn.lock().await;
        active
            .as_ref()
            .and_then(|active_turn| active_turn.tasks.values().next())
            .map(|task| Arc::clone(&task.turn_context))
    }

    pub(crate) async fn mark_thread_goal_turn_started(
        &self,
        turn_context: &TurnContext,
        token_usage: TokenUsage,
    ) {
        self.goal_runtime.accounting.lock().await.turn = Some(GoalTurnAccountingSnapshot::new(
            turn_context.sub_id.clone(),
            token_usage,
        ));

        if !self.enabled(Feature::Goals) {
            return;
        }
        if should_ignore_goal_for_mode(turn_context.collaboration_mode.mode) {
            self.clear_active_goal_accounting(turn_context).await;
            return;
        }
        let state_db = match self.state_db_for_thread_goals().await {
            Ok(Some(state_db)) => state_db,
            Ok(None) => return,
            Err(err) => {
                tracing::warn!("failed to open state db at turn start: {err}");
                return;
            }
        };
        match state_db.get_thread_goal(self.conversation_id).await {
            Ok(Some(goal))
                if matches!(
                    goal.status,
                    state_api::ThreadGoalStatus::Active
                        | state_api::ThreadGoalStatus::BudgetLimited
                ) =>
            {
                let mut accounting = self.goal_runtime.accounting.lock().await;
                if let Some(turn) = accounting.turn.as_mut()
                    && turn.turn_id == turn_context.sub_id
                {
                    turn.mark_active_goal(goal.goal_id.clone());
                }
                accounting.wall_clock.mark_active_goal(goal.goal_id);
            }
            Ok(Some(_)) | Ok(None) => {
                self.goal_runtime
                    .accounting
                    .lock()
                    .await
                    .wall_clock
                    .clear_active_goal();
            }
            Err(err) => {
                tracing::warn!("failed to read thread goal at turn start: {err}");
            }
        }
    }

    async fn mark_thread_goal_continuation_turn_started(&self, turn_id: String) {
        self.goal_runtime
            .mark_continuation_turn_started(turn_id)
            .await;
    }

    async fn take_thread_goal_continuation_turn(&self, turn_id: &str) -> bool {
        self.goal_runtime.take_continuation_turn(turn_id).await
    }

    async fn clear_reserved_goal_continuation_turn(&self, turn_state: &Arc<Mutex<TurnState>>) {
        let mut active_turn_guard = self.active_turn.lock().await;
        if let Some(active_turn) = active_turn_guard.as_ref()
            && active_turn.tasks.is_empty()
            && Arc::ptr_eq(&active_turn.turn_state, turn_state)
        {
            *active_turn_guard = None;
        }
    }

    pub(crate) async fn finish_thread_goal_turn(
        self: &Arc<Self>,
        turn_context: &TurnContext,
        turn_completed: bool,
    ) {
        if turn_completed
            && let Err(err) = self
                .account_thread_goal_progress(
                    turn_context,
                    BudgetLimitSteering::Suppressed,
                    TerminalMetricEmission::Emit,
                )
                .await
        {
            tracing::warn!("failed to account thread goal progress at turn end: {err}");
        }

        self.take_thread_goal_continuation_turn(&turn_context.sub_id)
            .await;
        if turn_completed {
            let mut accounting = self.goal_runtime.accounting.lock().await;
            if accounting
                .turn
                .as_ref()
                .is_some_and(|turn| turn.turn_id == turn_context.sub_id)
            {
                accounting.turn = None;
            }
        }
    }

    pub(crate) async fn handle_thread_goal_task_abort(
        &self,
        turn_context: Option<&TurnContext>,
        reason: TurnAbortReason,
    ) {
        if let Some(turn_context) = turn_context {
            self.take_thread_goal_continuation_turn(&turn_context.sub_id)
                .await;
            if let Err(err) = self
                .account_thread_goal_progress(
                    turn_context,
                    BudgetLimitSteering::Suppressed,
                    TerminalMetricEmission::Emit,
                )
                .await
            {
                tracing::warn!("failed to account thread goal progress after abort: {err}");
            }
            let mut accounting = self.goal_runtime.accounting.lock().await;
            if accounting
                .turn
                .as_ref()
                .is_some_and(|turn| turn.turn_id == turn_context.sub_id)
            {
                accounting.turn = None;
            }
        }

        if reason == TurnAbortReason::Interrupted
            && let Err(err) = self.pause_active_thread_goal_for_interrupt().await
        {
            tracing::warn!("failed to pause active thread goal after interrupt: {err}");
        }
    }

    pub(crate) async fn account_thread_goal_progress(
        &self,
        turn_context: &TurnContext,
        budget_limit_steering: BudgetLimitSteering,
        terminal_metric_emission: TerminalMetricEmission,
    ) -> anyhow::Result<()> {
        if !self.enabled(Feature::Goals) {
            return Ok(());
        }
        if should_ignore_goal_for_mode(turn_context.collaboration_mode.mode) {
            return Ok(());
        }
        let Some(state_db) = self.state_db_for_thread_goals().await? else {
            return Ok(());
        };
        let _accounting_permit = self.goal_runtime.accounting_permit().await?;
        let current_token_usage = self.total_token_usage().await.unwrap_or_default();
        let (token_delta, expected_goal_id, time_delta_seconds) = {
            let accounting = self.goal_runtime.accounting.lock().await;
            let Some(turn) = accounting
                .turn
                .as_ref()
                .filter(|turn| turn.turn_id == turn_context.sub_id)
            else {
                return Ok(());
            };
            if !turn.active_this_turn() {
                return Ok(());
            }
            (
                turn.token_delta_since_last_accounting(&current_token_usage),
                turn.active_goal_id(),
                accounting.wall_clock.time_delta_since_last_accounting(),
            )
        };
        if time_delta_seconds == 0 && token_delta <= 0 {
            return Ok(());
        }
        let previous_status = self
            .current_goal_status_for_metrics(&state_db, expected_goal_id.as_deref())
            .await?;
        let outcome = state_db
            .account_thread_goal_usage(
                self.conversation_id,
                time_delta_seconds,
                token_delta,
                state_api::ThreadGoalAccountingMode::ActiveOnly,
                expected_goal_id.as_deref(),
            )
            .await?;
        let budget_limit_was_already_reported = {
            let reported_goal_id = self.goal_runtime.budget_limit_reported_goal_id.lock().await;
            expected_goal_id
                .as_deref()
                .is_some_and(|goal_id| reported_goal_id.as_deref() == Some(goal_id))
        };
        let goal = match outcome {
            state_api::ThreadGoalAccountingOutcome::Updated(goal) => {
                let clear_active_goal = match goal.status {
                    state_api::ThreadGoalStatus::Active => false,
                    state_api::ThreadGoalStatus::BudgetLimited => {
                        matches!(budget_limit_steering, BudgetLimitSteering::Suppressed)
                    }
                    state_api::ThreadGoalStatus::Paused | state_api::ThreadGoalStatus::Complete => {
                        true
                    }
                };
                {
                    let mut accounting = self.goal_runtime.accounting.lock().await;
                    if let Some(turn) = accounting
                        .turn
                        .as_mut()
                        .filter(|turn| turn.turn_id == turn_context.sub_id)
                    {
                        turn.mark_accounted(current_token_usage);
                        if clear_active_goal {
                            turn.clear_active_goal();
                        }
                    }
                    accounting.wall_clock.mark_accounted(time_delta_seconds);
                    if clear_active_goal {
                        accounting.wall_clock.clear_active_goal();
                    }
                }
                if matches!(terminal_metric_emission, TerminalMetricEmission::Emit) {
                    self.emit_goal_terminal_metrics_if_status_changed(previous_status, &goal);
                }
                goal
            }
            state_api::ThreadGoalAccountingOutcome::Unchanged(_) => return Ok(()),
        };
        let should_steer_budget_limit =
            matches!(budget_limit_steering, BudgetLimitSteering::Allowed)
                && goal.status == state_api::ThreadGoalStatus::BudgetLimited
                && !budget_limit_was_already_reported;
        let goal_status = goal.status;
        let goal_id = goal.goal_id.clone();
        if goal_status != state_api::ThreadGoalStatus::BudgetLimited {
            *self.goal_runtime.budget_limit_reported_goal_id.lock().await = None;
        }
        let goal = protocol_goal_from_state(goal);
        self.send_event(
            turn_context,
            EventMsg::ThreadGoalUpdated(ThreadGoalUpdatedEvent {
                thread_id: self.conversation_id,
                turn_id: Some(turn_context.sub_id.clone()),
                goal: goal.clone(),
            }),
        )
        .await;
        if should_steer_budget_limit {
            match self
                .goal_steering_item(GoalPromptKind::BudgetLimit, &goal)
                .await
            {
                Ok(item) => {
                    if self
                        .inject_goal_context(item)
                        .await
                        .is_err()
                    {
                        tracing::debug!(
                            "skipping budget-limit goal steering because no turn is active"
                        );
                    }
                    *self.goal_runtime.budget_limit_reported_goal_id.lock().await = Some(goal_id);
                }
                Err(err) => {
                    // Leave the goal unreported so the steering is retried once
                    // the override is fixed. The retry only happens when the
                    // next accounting pass sees a usage delta while the goal is
                    // still budget-limited; a goal that stops consuming usage
                    // will not re-emit the wrap-up instruction.
                    tracing::warn!(
                        "skipping budget-limit goal steering; it will retry only on the next goal usage delta: {err}"
                    );
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn account_thread_goal_before_external_mutation(&self) -> anyhow::Result<()> {
        if let Some(turn_context) = self.active_turn_context().await {
            return self
                .account_thread_goal_progress(
                    turn_context.as_ref(),
                    BudgetLimitSteering::Suppressed,
                    TerminalMetricEmission::Emit,
                )
                .await;
        }

        let Some(state_db) = self.state_db_for_thread_goals().await? else {
            return Ok(());
        };
        self.account_thread_goal_wall_clock_usage(
            &state_db,
            state_api::ThreadGoalAccountingMode::ActiveOnly,
            TerminalMetricEmission::Suppress,
        )
        .await?;
        Ok(())
    }

    async fn account_thread_goal_wall_clock_usage(
        &self,
        state_db: &SharedStateDbRuntime,
        mode: state_api::ThreadGoalAccountingMode,
        terminal_metric_emission: TerminalMetricEmission,
    ) -> anyhow::Result<Option<ThreadGoal>> {
        let _accounting_permit = self.goal_runtime.accounting_permit().await?;
        let (time_delta_seconds, expected_goal_id) = {
            let accounting = self.goal_runtime.accounting.lock().await;
            (
                accounting.wall_clock.time_delta_since_last_accounting(),
                accounting.wall_clock.active_goal_id(),
            )
        };
        if time_delta_seconds == 0 {
            return Ok(None);
        }
        let previous_status = self
            .current_goal_status_for_metrics(state_db, expected_goal_id.as_deref())
            .await?;

        match state_db
            .account_thread_goal_usage(
                self.conversation_id,
                time_delta_seconds,
                /*token_delta*/ 0,
                mode,
                expected_goal_id.as_deref(),
            )
            .await?
        {
            state_api::ThreadGoalAccountingOutcome::Updated(goal) => {
                if matches!(terminal_metric_emission, TerminalMetricEmission::Emit) {
                    self.emit_goal_terminal_metrics_if_status_changed(previous_status, &goal);
                }
                self.goal_runtime
                    .accounting
                    .lock()
                    .await
                    .wall_clock
                    .mark_accounted(time_delta_seconds);
                let goal = protocol_goal_from_state(goal);
                Ok(Some(goal))
            }
            state_api::ThreadGoalAccountingOutcome::Unchanged(goal) => {
                {
                    let mut accounting = self.goal_runtime.accounting.lock().await;
                    accounting.wall_clock.reset_baseline();
                    accounting.wall_clock.clear_active_goal();
                }
                if let Some(goal) = goal {
                    let goal = protocol_goal_from_state(goal);
                    return Ok(Some(goal));
                }
                Ok(None)
            }
        }
    }

    async fn pause_active_thread_goal_for_interrupt(&self) -> anyhow::Result<()> {
        if should_ignore_goal_for_mode(self.collaboration_mode().await.mode) {
            return Ok(());
        }

        if !self.enabled(Feature::Goals) {
            return Ok(());
        }

        let _continuation_guard = self
            .goal_runtime
            .continuation_lock
            .acquire()
            .await
            .context("goal continuation semaphore closed")?;
        let Some(state_db) = self.state_db_for_thread_goals().await? else {
            return Ok(());
        };
        self.account_thread_goal_wall_clock_usage(
            &state_db,
            state_api::ThreadGoalAccountingMode::ActiveStatusOnly,
            TerminalMetricEmission::Emit,
        )
        .await?;
        let Some(goal) = state_db
            .pause_active_thread_goal(self.conversation_id)
            .await?
        else {
            return Ok(());
        };
        let goal = protocol_goal_from_state(goal);
        *self.goal_runtime.budget_limit_reported_goal_id.lock().await = None;
        self.goal_runtime
            .accounting
            .lock()
            .await
            .wall_clock
            .clear_active_goal();
        self.send_event_raw(Event {
            id: uuid::Uuid::new_v4().to_string(),
            msg: EventMsg::ThreadGoalUpdated(ThreadGoalUpdatedEvent {
                thread_id: self.conversation_id,
                turn_id: None,
                goal,
            }),
        })
        .await;
        Ok(())
    }

    pub(crate) async fn restore_thread_goal_runtime_after_resume(&self) -> anyhow::Result<()> {
        if !self.enabled(Feature::Goals) {
            return Ok(());
        }
        if should_ignore_goal_for_mode(self.collaboration_mode().await.mode) {
            tracing::debug!(
                "skipping goal runtime restore while current collaboration mode ignores goals"
            );
            return Ok(());
        }

        let _continuation_guard = self
            .goal_runtime
            .continuation_lock
            .acquire()
            .await
            .context("goal continuation semaphore closed")?;
        let Some(state_db) = self.state_db_for_thread_goals().await? else {
            return Ok(());
        };
        let Some(goal) = state_db.get_thread_goal(self.conversation_id).await? else {
            self.clear_stopped_thread_goal_runtime_state().await;
            return Ok(());
        };
        match goal.status {
            state_api::ThreadGoalStatus::Active => {
                self.goal_runtime
                    .accounting
                    .lock()
                    .await
                    .wall_clock
                    .mark_active_goal(goal.goal_id);
            }
            state_api::ThreadGoalStatus::Paused
            | state_api::ThreadGoalStatus::BudgetLimited
            | state_api::ThreadGoalStatus::Complete => {
                self.clear_stopped_thread_goal_runtime_state().await;
            }
        }
        Ok(())
    }

    pub(crate) async fn maybe_continue_goal_if_idle_runtime(self: &Arc<Self>) {
        self.maybe_start_turn_for_pending_work().await;
        self.maybe_start_goal_continuation_turn().await;
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "goal continuation reservation must atomically check pending work and reserve the active turn"
    )]
    async fn maybe_start_goal_continuation_turn(self: &Arc<Self>) {
        let restart_permit = match self
            .services
            .agent_control
            .acquire_runtime_restart_permit()
            .await
        {
            Ok(restart_permit) => Some(restart_permit),
            Err(_) => {
                #[cfg(test)]
                if self
                    .goal_continuation_before_launch_hook
                    .lock()
                    .await
                    .as_ref()
                    .is_some_and(|hook| hook.allow_missing_restart_permit)
                {
                    None
                } else {
                    return;
                }
                #[cfg(not(test))]
                return;
            }
        };
        let restart_pending_work = match self.start_goal_continuation_turn().await {
            Ok(restart_pending_work) => restart_pending_work,
            Err(err) => {
                tracing::warn!("failed to start goal continuation: {err}");
                true
            }
        };
        drop(restart_permit);
        if restart_pending_work {
            self.maybe_start_turn_for_pending_work().await;
        }
    }

    /// The caller owns the restart permit while reserving and launching work.
    #[expect(clippy::await_holding_invalid_type, reason = "the scheduler and active_turn locks are held atomically so a goal continuation cannot race another turn start")]
    async fn start_goal_continuation_turn(self: &Arc<Self>) -> anyhow::Result<bool> {
        let _continuation_guard = self.goal_runtime.continuation_lock.acquire().await?;
        let Some(candidate) = self.goal_continuation_candidate_if_active().await? else {
            return Ok(false);
        };

        let turn_state = {
            let _scheduler = self.scheduler.lock().await;
            self.sync_mailbox_pending_buffer().await;
            let mut active_turn = self.active_turn.lock().await;
            if active_turn.is_some() || self.has_pending_turn_input_locked().await {
                return Ok(false);
            }
            let active_turn = active_turn.get_or_insert_with(ActiveTurn::default);
            Arc::clone(&active_turn.turn_state)
        };
        {
            let mut turn_state = turn_state.lock().await;
            turn_state.defer_async_input_to_next_turn();
            for item in candidate.items {
                turn_state.push_pending_input(PendingInputItem::GoalContext(item.into()));
            }
        }
        self.goal_continuation_before_launch_hook().await;
        match self
            .check_goal_continuation_after_reservation(&candidate.goal_id, &turn_state)
            .await
        {
            Ok(true) => {}
            Ok(false) => return Ok(true),
            Err(err) => {
                self.clear_reserved_goal_continuation_turn(&turn_state)
                    .await;
                return Err(err);
            }
        }

        let turn_context = self
            .new_default_turn_with_sub_id(uuid::Uuid::new_v4().to_string())
            .await;
        self.maybe_emit_unknown_model_warning_for_turn(turn_context.as_ref())
            .await;
        let still_reserved = {
            let active_turn = self.active_turn.lock().await;
            active_turn.as_ref().is_some_and(|active_turn| {
                active_turn.tasks.is_empty() && Arc::ptr_eq(&active_turn.turn_state, &turn_state)
            })
        };
        if !still_reserved {
            self.clear_reserved_goal_continuation_turn(&turn_state)
                .await;
            return Ok(true);
        }
        self.mark_thread_goal_continuation_turn_started(turn_context.sub_id.clone())
            .await;
        let started_turn_id = turn_context.sub_id.clone();
        let mut status = self.subscribe_own_agent_status();
        self.start_task_without_external_pending_input(
            turn_context,
            Vec::new(),
            RegularTask::new(),
        )
        .await;
        // RegularTask owns the real typed start event. Wait for that audit fact
        // while still holding the scheduling permit, before prepare can abort it.
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            loop {
                let _ = status.borrow_and_update();
                if self.display_rollout_items.lock().await.stored_items().any(|item| {
                    matches!(
                        item,
                        protocol::protocol::RolloutItem::EventMsg(EventMsg::TurnStarted(event))
                            if event.turn_id == started_turn_id
                    )
                }) {
                    return Ok::<(), anyhow::Error>(());
                }
                status
                    .changed()
                    .await
                    .context("goal continuation status channel closed")?;
            }
        })
        .await
        .context("goal continuation did not publish its turn start")??;
        Ok(false)
    }

    pub(crate) fn continue_goal_with_restart_permit<'a>(
        self: &'a Arc<Self>,
        _permit: &'a crate::thread::RuntimeRestartPermit,
    ) -> futures::future::BoxFuture<'a, anyhow::Result<bool>> {
        Box::pin(async move { self.start_goal_continuation_turn().await })
    }

    async fn check_goal_continuation_after_reservation(
        &self,
        goal_id: &str,
        turn_state: &Arc<Mutex<TurnState>>,
    ) -> anyhow::Result<bool> {
        let goal_is_current = match self.state_db_for_thread_goals().await? {
            Some(state_db) => self
                .read_goal_for_continuation(state_db.as_ref())
                .await?
                .is_some_and(|goal| {
                    goal.goal_id == goal_id && goal.status == state_api::ThreadGoalStatus::Active
                }),
            None => false,
        };
        if !goal_is_current {
            self.clear_reserved_goal_continuation_turn(turn_state).await;
        }
        Ok(goal_is_current)
    }

    #[cfg(test)]
    async fn goal_continuation_before_launch_hook(&self) {
        let hook = self
            .goal_continuation_before_launch_hook
            .lock()
            .await
            .clone();
        let Some(hook) = hook else {
            return;
        };
        if let Some(tx) = hook.started_tx.lock().await.take() {
            let _ = tx.send(());
        }
        if let Some(rx) = hook.continue_rx.lock().await.take() {
            let _ = rx.await;
        }
    }

    #[cfg(not(test))]
    async fn goal_continuation_before_launch_hook(&self) {}

    async fn goal_continuation_candidate_if_active(
        self: &Arc<Self>,
    ) -> anyhow::Result<Option<GoalContinuationCandidate>> {
        if self.has_pending_goal_continuation_input().await {
            return Ok(None);
        }
        if !self.enabled(Feature::Goals) {
            return Ok(None);
        }
        if should_ignore_goal_for_mode(self.collaboration_mode().await.mode) {
            tracing::debug!("skipping active goal continuation while plan mode is active");
            return Ok(None);
        }
        let state_db = match self.state_db_for_thread_goals().await? {
            Some(state_db) => state_db,
            None => {
                tracing::debug!("skipping active goal continuation for ephemeral thread");
                return Ok(None);
            }
        };
        let goal = match self.read_goal_for_continuation(state_db.as_ref()).await? {
            Some(goal) => goal,
            None => {
                tracing::debug!("skipping active goal continuation because no goal is set");
                return Ok(None);
            }
        };
        if goal.status != state_api::ThreadGoalStatus::Active {
            tracing::debug!(status = ?goal.status, "skipping inactive thread goal");
            return Ok(None);
        }
        let goal_id = goal.goal_id.clone();
        let goal = protocol_goal_from_state(goal);
        Ok(Some(GoalContinuationCandidate {
            goal_id,
            items: vec![self
                .goal_steering_item(GoalPromptKind::Continuation, &goal)
                .await?],
        }))
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "goal continuation candidate selection must inspect pending input under the scheduler lock"
    )]
    async fn has_pending_goal_continuation_input(&self) -> bool {
        let _scheduler = self.scheduler.lock().await;
        self.sync_mailbox_pending_buffer().await;
        self.active_turn.lock().await.is_some() || self.has_pending_turn_input_locked().await
    }

    async fn read_goal_for_continuation(
        &self,
        state_db: &dyn state_api::StateDbRuntime,
    ) -> anyhow::Result<Option<state_api::ThreadGoal>> {
        #[cfg(test)]
        if let Some(hook) = self
            .goal_continuation_before_launch_hook
            .lock()
            .await
            .as_ref()
        {
            hook.goal_read_count
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        state_db.get_thread_goal(self.conversation_id).await
    }

    pub(crate) async fn thread_post_turn_state(&self) -> ThreadPostTurnState {
        if self.has_active_turn_or_pending_input().await {
            return select_thread_post_turn_state(ThreadPostTurnInputs {
                has_pending_turn_input: true,
                ..ThreadPostTurnInputs::default()
            });
        }
        if !self.enabled(Feature::Goals) {
            return self.thread_idle_or_completion().await;
        }
        if should_ignore_goal_for_mode(self.collaboration_mode().await.mode) {
            tracing::debug!("skipping active goal continuation while plan mode is active");
            return self.thread_idle_or_completion().await;
        }
        let state_db = match self.state_db_for_thread_goals().await {
            Ok(Some(state_db)) => state_db,
            Ok(None) => return self.thread_idle_or_completion().await,
            Err(err) => {
                tracing::warn!("failed to open state db for post-turn goal state: {err}");
                return self.thread_idle_or_completion().await;
            }
        };
        let goal = match state_db.get_thread_goal(self.conversation_id).await {
            Ok(Some(goal)) => goal,
            Ok(None) => return self.thread_idle_or_completion().await,
            Err(err) => {
                tracing::warn!("failed to read thread goal for post-turn state: {err}");
                return self.thread_idle_or_completion().await;
            }
        };
        match goal.status {
            state_api::ThreadGoalStatus::Active => {
                select_thread_post_turn_state(ThreadPostTurnInputs {
                    active_goal_id: Some(goal.goal_id),
                    ..ThreadPostTurnInputs::default()
                })
            }
            state_api::ThreadGoalStatus::Complete
            | state_api::ThreadGoalStatus::Paused
            | state_api::ThreadGoalStatus::BudgetLimited => self.thread_idle_or_completion().await,
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active and pending input are sampled together under the scheduler lock"
    )]
    pub(crate) async fn has_active_turn_or_pending_input(&self) -> bool {
        let _scheduler = self.scheduler.lock().await;
        self.has_active_turn_or_pending_input_locked().await
    }

    async fn has_active_turn_or_pending_input_locked(&self) -> bool {
        self.sync_mailbox_pending_buffer().await;
        self.active_turn.lock().await.is_some() || self.has_pending_turn_input_locked().await
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the scheduler cannot register a dequeued submission between activity and handoff samples"
    )]
    pub(crate) async fn has_native_turn_or_pending_input(&self) -> bool {
        let in_handoff = || {
            self.native_submissions_in_handoff
                .load(std::sync::atomic::Ordering::Acquire) != 0
        };
        let _scheduler = self.scheduler.lock().await;
        in_handoff() || self.has_active_turn_or_pending_input_locked().await || in_handoff()
    }

    async fn thread_idle_or_completion(&self) -> ThreadPostTurnState {
        if Box::pin(self.has_active_direct_child()).await {
            return select_thread_post_turn_state(ThreadPostTurnInputs {
                has_active_direct_child: true,
                ..ThreadPostTurnInputs::default()
            });
        }
        select_thread_post_turn_state(ThreadPostTurnInputs {
            has_wait_command: Box::pin(self.has_wait_command()).await,
            has_active_event_subscription: self.has_active_event_subscription(),
            ..ThreadPostTurnInputs::default()
        })
    }
}

impl Session {
    async fn state_db_for_thread_goals(&self) -> anyhow::Result<Option<SharedStateDbRuntime>> {
        let config = self.get_config().await;
        if config.ephemeral {
            return Ok(None);
        }

        let state_db: SharedStateDbRuntime = if let Some(state_db) = self.state_db() {
            state_db
        } else if let Some(state_db) = self.goal_runtime.state_db.lock().await.clone() {
            state_db
        } else {
            anyhow::bail!("thread goals require a local persisted thread with a state database");
        };

        let thread_metadata_present = state_db
            .get_thread(self.conversation_id)
            .await
            .context("failed to read thread metadata before reconciling thread goals")?
            .is_some();
        if !thread_metadata_present {
            // The goal state machine only reads the state-DB thread row and goal
            // row. When that row already exists (the common case for a loaded
            // thread), opening the state DB needs no rollout write, so the
            // read-only lifecycle query must not pay a rollout persist + file
            // flush here. Only materialize the rollout when the metadata row is
            // actually missing and must be bootstrapped from the rollout path.
            self.try_ensure_rollout_materialized()
                .await
                .context("failed to materialize rollout before opening state db for thread goals")?;
            let rollout_path = self
                .current_rollout_path()
                .await
                .context("failed to locate rollout before reconciling thread goals")?
                .ok_or_else(|| {
                    anyhow::anyhow!("thread goals require materialized thread metadata")
                })?;
            let metadata = self
                .thread_metadata_for_goal_state_db(rollout_path.as_path(), &config)
                .await;
            insert_thread_metadata_if_absent(
                state_db.as_ref(),
                metadata,
                "thread_goals_metadata_bootstrap",
            )
            .await
            .context("failed to insert thread metadata before reconciling thread goals")?;
            let thread_metadata_present = state_db
                .get_thread(self.conversation_id)
                .await
                .context("failed to read thread metadata after reconciling thread goals")?
                .is_some();
            if !thread_metadata_present {
                anyhow::bail!("thread metadata is unavailable after reconciling thread goals");
            }
        }

        *self.goal_runtime.state_db.lock().await = Some(state_db.clone());
        Ok(Some(state_db))
    }

    async fn thread_metadata_for_goal_state_db(
        &self,
        rollout_path: &Path,
        config: &crate::config::Config,
    ) -> state_api::ThreadMetadata {
        let thread_config = self.thread_config_snapshot().await;
        let updated_at = rollout_modified_at_utc(rollout_path)
            .await
            .unwrap_or_else(Utc::now);
        let mut builder = state_api::ThreadMetadataBuilder::new(
            self.conversation_id,
            rollout_path.to_path_buf(),
            updated_at,
            thread_config.session_source.clone(),
        );
        builder.updated_at = Some(updated_at);
        builder.thread_source = thread_config.thread_source;
        builder.model_provider = Some(config.model_provider_id.clone());
        builder.cwd = thread_config.cwd.to_path_buf();
        builder.sandbox_policy =
            crate::thread::thread_config_snapshot_sandbox_policy(&thread_config);
        builder.approval_mode = thread_config.approval_policy;

        let mut metadata = builder.build(config.model_provider_id.as_str());
        metadata.model = Some(thread_config.model);
        metadata.reasoning_effort = thread_config.reasoning_effort;
        metadata
    }

    pub(crate) async fn require_state_db_for_thread_goals(
        &self,
    ) -> anyhow::Result<SharedStateDbRuntime> {
        self.state_db_for_thread_goals().await?.ok_or_else(|| {
            anyhow::anyhow!("thread goals require a persisted thread; this thread is ephemeral")
        })
    }
}

async fn rollout_modified_at_utc(path: &Path) -> Option<DateTime<Utc>> {
    tokio::fs::metadata(path)
        .await
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .map(DateTime::<Utc>::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::ThreadId;
    use protocol::protocol::ThreadGoalStatus;

    fn goal(objective: &str) -> ThreadGoal {
        ThreadGoal {
            thread_id: ThreadId::new(),
            objective: objective.to_string(),
            status: ThreadGoalStatus::Active,
            token_budget: Some(10_000),
            tokens_used: 1_234,
            time_used_seconds: 56,
            created_at: 1,
            updated_at: 2,
        }
    }

    fn message_text(item: ResponseInputItem) -> String {
        let ResponseInputItem::Message { content, .. } = item else {
            panic!("goal steering must be a user message");
        };
        let [protocol::models::ContentItem::InputText { text }] = content.as_slice() else {
            panic!("goal steering must be a single input text");
        };
        text.clone()
    }

    /// The test session's cwd is its codex home, so `<cwd>/.morpheus/goals` and
    /// `<codex_home>/goals` are distinct directories. Writing different
    /// templates to both proves which one the session actually read.
    #[tokio::test]
    async fn session_prefers_workspace_goal_prompt_over_user_home() {
        let (session, _context) = crate::test_support::make_session_and_context().await;
        let codex_home = session.codex_home().await;
        let workspace_goals = codex_home.join(".morpheus").join("goals");
        let user_goals = codex_home.join("goals");
        std::fs::create_dir_all(workspace_goals.as_path()).expect("create workspace goals dir");
        std::fs::create_dir_all(user_goals.as_path()).expect("create user goals dir");
        std::fs::write(
            workspace_goals.join("continuation.md").as_path(),
            "Workspace continuation for {{ objective }} ({{ tokens_used }} tokens)\n",
        )
        .expect("write workspace override");
        std::fs::write(
            user_goals.join("continuation.md").as_path(),
            "User continuation\n",
        )
        .expect("write user override");

        let item = session
            .goal_steering_item(GoalPromptKind::Continuation, &goal("ship it"))
            .await
            .expect("override renders");
        let text = message_text(item);

        assert!(
            text.contains("Workspace continuation for ship it (1234 tokens)"),
            "unexpected goal context: {text}"
        );
        assert!(
            !text.contains("User continuation"),
            "workspace override must win over user home: {text}"
        );
        assert!(!text.contains("Continue working toward the active thread goal"));
    }

    /// With only a user-home override the session must still read it.
    #[tokio::test]
    async fn session_reads_user_home_goal_prompt_override() {
        let (session, _context) = crate::test_support::make_session_and_context().await;
        let codex_home = session.codex_home().await;
        let user_goals = codex_home.join("goals");
        std::fs::create_dir_all(user_goals.as_path()).expect("create user goals dir");
        std::fs::write(
            user_goals.join("budget_limit.md").as_path(),
            "User budget wrap-up for {{ objective }}\n",
        )
        .expect("write user override");

        let mut budget_limited = goal("ship it");
        budget_limited.status = ThreadGoalStatus::BudgetLimited;
        let item = session
            .goal_steering_item(GoalPromptKind::BudgetLimit, &budget_limited)
            .await
            .expect("override renders");
        let text = message_text(item);

        assert!(
            text.contains("User budget wrap-up for ship it"),
            "unexpected goal context: {text}"
        );
    }

    /// With no override on disk the session must fall back to the embedded
    /// prompt rather than failing.
    #[tokio::test]
    async fn session_falls_back_to_builtin_goal_prompt() {
        let (session, _context) = crate::test_support::make_session_and_context().await;

        let item = session
            .goal_steering_item(GoalPromptKind::Continuation, &goal("ship it"))
            .await
            .expect("builtin renders");
        let text = message_text(item);

        assert!(text.contains("Continue working toward the active thread goal"));
    }

    /// The read-only lifecycle/goal state query (`thread_post_turn_state`) must
    /// not materialize the rollout (persist + file flush) when the state-DB
    /// thread row already exists. This is the path `thread/read` uses to fill
    /// the lifecycle overlay; persisting there was pure overhead (p90 ~311ms on
    /// a large thread).
    #[tokio::test]
    async fn read_status_query_does_not_materialize_when_metadata_present() -> anyhow::Result<()> {
        let (sess, _tc, _service) = crate::test_support::make_session_and_context_with_native_runtime(
            None,
            |config| {
                config
                    .features
                    .enable(Feature::Goals)
                    .expect("enable goals");
            },
        )
        .await;
        assert!(sess.live_thread().is_some(), "fixture must have a live thread");
        let state_db = sess.state_db().expect("fixture must have a state db");
        assert!(
            state_db
                .get_thread(sess.conversation_id)
                .await?
                .is_some(),
            "fixture thread must already have a state-DB metadata row"
        );
        state_db
            .insert_thread_goal(
                sess.conversation_id,
                "completed goal",
                state_api::ThreadGoalStatus::Complete,
                Some(1000),
            )
            .await?;

        sess.rollout_materialize_count
            .store(0, std::sync::atomic::Ordering::SeqCst);
        let state = sess.thread_post_turn_state().await;
        assert_eq!(state, ThreadPostTurnState::ThreadCompletion);
        assert_eq!(
            sess.rollout_materialize_count
                .load(std::sync::atomic::Ordering::SeqCst),
            0,
            "read-only lifecycle query must not persist when the metadata row exists"
        );
        Ok(())
    }

    /// The lifecycle conclusion for an idle thread must be unchanged by the
    /// no-persist read path: an Active goal still yields a continuation state,
    /// while Complete/Paused/BudgetLimited yield completion — all without a
    /// rollout persist when the metadata row is present.
    #[tokio::test]
    async fn read_status_conclusions_match_goal_status_without_persisting() -> anyhow::Result<()> {
        let (sess, _tc, _service) = crate::test_support::make_session_and_context_with_native_runtime(
            None,
            |config| {
                config
                    .features
                    .enable(Feature::Goals)
                    .expect("enable goals");
            },
        )
        .await;
        let state_db = sess.state_db().expect("state db");
        let cases = [
            (state_api::ThreadGoalStatus::Active, true),
            (state_api::ThreadGoalStatus::Complete, false),
            (state_api::ThreadGoalStatus::Paused, false),
            (state_api::ThreadGoalStatus::BudgetLimited, false),
        ];
        for (status, is_continuation) in cases {
            let _ = state_db.delete_thread_goal(sess.conversation_id).await;
            state_db
                .insert_thread_goal(
                    sess.conversation_id,
                    "matrix goal",
                    status,
                    Some(1000),
                )
                .await?;
            sess.rollout_materialize_count
                .store(0, std::sync::atomic::Ordering::SeqCst);
            let state = sess.thread_post_turn_state().await;
            if is_continuation {
                assert!(
                    matches!(state, ThreadPostTurnState::GoContextContinuation { .. }),
                    "Active goal must yield continuation, got {state:?}"
                );
            } else {
                assert_eq!(
                    state,
                    ThreadPostTurnState::ThreadCompletion,
                    "non-active goal must yield completion"
                );
            }
            assert_eq!(
                sess.rollout_materialize_count
                    .load(std::sync::atomic::Ordering::SeqCst),
                0,
                "read path must not persist for status {status:?}"
            );
        }
        Ok(())
    }
}
