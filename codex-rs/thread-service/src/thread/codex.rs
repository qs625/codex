use crate::PendingInputItem;
use crate::agent::AgentStatus;
use crate::session::Codex;
use crate::session::SessionSettingsUpdate;
use crate::session::SteerInputError;
use agent_runtime::ThreadIdleReason;
use agent_runtime::ThreadPostTurnState;
use features::Feature;
use utils_absolute_path::AbsolutePathBuf;
use config_service::Config;
use config_service::ConstraintResult;
use mcp_service_api::McpToolRuntime;
use protocol::error::ProtocolErr;
use protocol::error::ProtocolResult;
use protocol::mcp::CallToolResult;
use protocol::mcp::ReadResourceRequestParams;
#[cfg(test)]
use protocol::models::ContentItem;
#[cfg(test)]
use protocol::models::ResponseInputItem;
use protocol::models::ResponseItem;
use protocol::protocol::Event;
use protocol::protocol::EventMsg;
use protocol::protocol::Op;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionConfiguredEvent;
use protocol::protocol::SessionSource;
use protocol::protocol::Submission;
use protocol::protocol::ThreadMemoryMode;
use protocol::protocol::TurnEnvironmentSelection;
use protocol::protocol::W3cTraceContext;
use protocol::user_input::UserInput;
use session_telemetry_api::SharedSessionTelemetry;
use state_api::ExternalGoalSet;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use thread_service_api::AppServerClientInfo;
use thread_service_api::ThreadTurnContextOverrides;
use thread_service_api::ThreadConfigSnapshot;
use thread_service_api::ThreadRuntimeStatus;
use thread_store_api::StoredThread;
use thread_store_api::StoredThreadHistory;
use thread_store_api::ThreadMetadataPatch;
use thread_store_api::ThreadStoreError;
use thread_store_api::ThreadStoreResult;
use tokio::sync::Mutex;
use tokio::sync::watch;

use crate::StateDbHandle;

pub fn thread_config_snapshot_sandbox_policy(
    config_snapshot: &ThreadConfigSnapshot,
) -> SandboxPolicy {
    let file_system_sandbox_policy = config_snapshot
        .permission_profile
        .file_system_sandbox_policy();
    sandboxing_api::compatibility_sandbox_policy_for_permission_profile(
        &config_snapshot.permission_profile,
        &file_system_sandbox_policy,
        config_snapshot.permission_profile.network_sandbox_policy(),
        config_snapshot.cwd.as_path(),
    )
}

pub struct SessionThread {
    pub(crate) codex: Codex,
    pub(crate) session_source: SessionSource,
    session_configured: SessionConfiguredEvent,
    rollout_path: Option<PathBuf>,
    out_of_band_elicitation_count: Mutex<u64>,
    client_recovery_lock: Mutex<()>,
}

/// Records a user-role session-prefix message without creating a new user turn boundary.
#[cfg(test)]
pub(crate) async fn inject_user_message_without_turn_for_test(
    thread: &SessionThread,
    message: String,
) {
    let content = vec![ContentItem::InputText { text: message }];
    let message = ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: content.clone(),
        phase: None,
    };
    let pending_item = ResponseInputItem::Message {
        role: "user".to_string(),
        content,
        phase: None,
    };
    if thread
        .codex
        .session
        .inject_hook_inspectable_items(vec![pending_item])
        .await
        .is_err()
        && let Ok(turn_context) = thread.codex.session.new_default_turn().await
    {
        thread
            .codex
            .session
            .record_conversation_items(turn_context.as_ref(), &[message])
            .await;
    }
}

/// Conduit for the bidirectional stream of messages that compose a thread
/// (formerly called a conversation) in Codex.
impl SessionThread {
    pub(crate) fn new(
        codex: Codex,
        session_configured: SessionConfiguredEvent,
        rollout_path: Option<PathBuf>,
        session_source: SessionSource,
    ) -> Self {
        Self {
            codex,
            session_source,
            session_configured,
            rollout_path,
            out_of_band_elicitation_count: Mutex::new(0),
            client_recovery_lock: Mutex::new(()),
        }
    }

    pub async fn runtime_thread_status(&self) -> ThreadRuntimeStatus {
        match self.codex.session.thread_post_turn_state().await {
            ThreadPostTurnState::ThreadActive
            | ThreadPostTurnState::GoContextContinuation { .. } => ThreadRuntimeStatus::Active,
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitCommand) => {
                ThreadRuntimeStatus::IdleWaitCommand
            }
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitChild) => {
                ThreadRuntimeStatus::IdleWaitChild
            }
            ThreadPostTurnState::ThreadIdle(ThreadIdleReason::WaitEventSubscription) => {
                ThreadRuntimeStatus::IdleWaitEventSubscription
            }
            ThreadPostTurnState::ThreadCompletion => ThreadRuntimeStatus::Complete,
        }
    }

    pub async fn submit(&self, op: Op) -> ProtocolResult<String> {
        self.codex.submit(op).await
    }

    /// Returns the session telemetry handle for thread-scoped production instrumentation.
    pub fn session_telemetry(&self) -> SharedSessionTelemetry {
        self.codex.session.services.session_telemetry.clone()
    }

    pub async fn running_terminal_commands(
        &self,
    ) -> Vec<command_service_api::RunningCommandSnapshot> {
        self.codex
            .session
            .services
            .command_service_state
            .running_processes_for_thread(self.codex.session.conversation_id)
            .await
            .into_iter()
            .filter(|command| command.tty)
            .collect()
    }

    /// All commands still running for this thread, terminal and non-terminal.
    ///
    /// Display reconciliation needs the full set: filtering to `tty` here would
    /// make a live non-terminal command look stale.
    pub async fn running_commands(
        &self,
    ) -> Vec<command_service_api::RunningCommandSnapshot> {
        self.codex
            .session
            .services
            .command_service_state
            .running_processes_for_thread(self.codex.session.conversation_id)
            .await
    }

    pub async fn write_terminal_bytes(
        &self,
        process_id: i32,
        expected_call_id: &str,
        input: Vec<u8>,
    ) -> Result<(), command_service_api::CommandSessionError> {
        self.codex
            .session
            .services
            .command_service_state
            .write_terminal_bytes(process_id, expected_call_id, input)
            .await
    }

    pub async fn resize_terminal(
        &self,
        process_id: i32,
        expected_call_id: &str,
        rows: u16,
        cols: u16,
    ) -> Result<(), command_service_api::CommandSessionError> {
        self.codex
            .session
            .services
            .command_service_state
            .resize_terminal(process_id, expected_call_id, rows, cols)
            .await
    }

    pub async fn terminate_terminal(
        &self,
        process_id: i32,
        expected_call_id: &str,
    ) -> Result<(), command_service_api::CommandSessionError> {
        self.codex
            .session
            .services
            .command_service_state
            .terminate_terminal(process_id, expected_call_id)
            .await
    }

    pub async fn shutdown_and_wait(&self) -> ProtocolResult<()> {
        self.codex.shutdown_and_wait().await
    }

    /// Wait until the underlying session loop has terminated.
    pub async fn wait_until_terminated(&self) {
        self.codex.session_loop_termination.clone().await;
    }

    pub(crate) fn emit_thread_resume_lifecycle(&self) {
        for contributor in self
            .codex
            .session
            .services
            .extensions
            .thread_lifecycle_contributors()
        {
            contributor.on_thread_resume(extension_api::ThreadResumeInput {
                session_store: &self.codex.session.services.session_extension_data,
                thread_store: &self.codex.session.services.thread_extension_data,
            });
        }
    }

    pub async fn apply_goal_resume_runtime_effects(&self) -> anyhow::Result<()> {
        self.codex
            .session
            .services
            .goal_service
            .restore_goal_runtime_after_resume(self.codex.session.as_ref())
            .await
            .map_err(anyhow::Error::msg)
    }

    pub async fn continue_active_goal_if_idle(&self) -> anyhow::Result<()> {
        self.codex
            .session
            .services
            .goal_service
            .maybe_continue_active_goal(self.codex.session.as_ref())
            .await
            .map_err(anyhow::Error::msg)
    }

    pub async fn prepare_external_goal_mutation(&self) {
        if let Err(err) = self
            .codex
            .session
            .services
            .goal_service
            .prepare_external_goal_mutation(self.codex.session.as_ref())
            .await
        {
            tracing::warn!("failed to prepare external goal mutation: {err}");
        }
    }

    pub async fn apply_external_goal_set(&self, external_set: ExternalGoalSet) {
        if let Err(err) = self
            .codex
            .session
            .services
            .goal_service
            .apply_external_goal_set(self.codex.session.as_ref(), external_set)
            .await
        {
            tracing::warn!("failed to apply external goal status runtime effects: {err}");
        }
    }

    pub async fn apply_external_goal_clear(&self) {
        if let Err(err) = self
            .codex
            .session
            .services
            .goal_service
            .apply_external_goal_clear(self.codex.session.as_ref())
            .await
        {
            tracing::warn!("failed to apply external goal clear runtime effects: {err}");
        }
    }

    #[doc(hidden)]
    pub async fn ensure_rollout_materialized(&self) {
        self.codex.session.ensure_rollout_materialized().await;
    }

    #[doc(hidden)]
    pub async fn flush_rollout(&self) -> std::io::Result<()> {
        self.codex.session.flush_rollout().await
    }

    pub async fn submit_with_trace(
        &self,
        op: Op,
        trace: Option<W3cTraceContext>,
    ) -> ProtocolResult<String> {
        self.codex.submit_with_trace(op, trace).await
    }

    /// Persist whether this thread is eligible for future memory generation.
    pub async fn set_thread_memory_mode(&self, mode: ThreadMemoryMode) -> anyhow::Result<()> {
        self.codex.set_thread_memory_mode(mode).await
    }

    pub async fn steer_input(
        &self,
        input: Vec<UserInput>,
        expected_turn_id: Option<&str>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> Result<String, SteerInputError> {
        self.codex
            .steer_input(input, expected_turn_id, responsesapi_client_metadata)
            .await
    }

    pub async fn set_app_server_client_info(
        &self,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        mcp_elicitations_auto_deny: bool,
    ) -> ConstraintResult<()> {
        self.codex
            .set_app_server_client_info(
                app_server_client_name,
                app_server_client_version,
                mcp_elicitations_auto_deny,
            )
            .await
    }

    /// Validate persistent turn context overrides without committing them.
    pub async fn validate_turn_context_overrides(
        &self,
        overrides: ThreadTurnContextOverrides,
    ) -> ConstraintResult<()> {
        let ThreadTurnContextOverrides {
            cwd,
            workspace_roots,
            profile_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox_policy,
            permission_profile,
            active_permission_profile,
            model_provider,
            model,
            effort,
            summary,
            service_tier,
            collaboration_mode,
            personality,
        } = overrides;
        let collaboration_mode = if let Some(collaboration_mode) = collaboration_mode {
            collaboration_mode
        } else {
            self.codex
                .session
                .collaboration_mode()
                .await
                .with_updates(model, effort, /*developer_instructions*/ None)
        };

        let updates = SessionSettingsUpdate {
            cwd,
            workspace_roots,
            profile_workspace_roots,
            approval_policy,
            approvals_reviewer,
            sandbox_policy,
            permission_profile,
            active_permission_profile,
            model_provider,
            collaboration_mode: Some(collaboration_mode),
            reasoning_summary: summary,
            service_tier,
            personality,
            ..Default::default()
        };
        self.codex.session.validate_settings(&updates).await
    }

    pub async fn update_run_config(
        &self,
        run_config: protocol::protocol::ThreadRunConfig,
    ) -> ProtocolResult<()> {
        self.codex.session.update_run_config(run_config).await
    }

    /// Repair sticky resume metadata on a live native thread before app-server
    /// accepts a turn for a persisted root thread.
    pub async fn apply_persisted_resume_metadata(
        &self,
        resume_config: Config,
        cwd: AbsolutePathBuf,
        root_agent_role: Option<String>,
        root_agent_role_description: Option<String>,
        root_agent_role_instructions: Option<String>,
        root_applied_base_instructions: Option<String>,
        hooks_policy: thread_service_api::LiveThreadHooksPolicy,
    ) -> ConstraintResult<()> {
        self.codex
            .session
            .apply_persisted_resume_metadata(
                resume_config,
                cwd,
                root_agent_role,
                root_agent_role_description,
                root_agent_role_instructions,
                root_applied_base_instructions,
                hooks_policy,
            )
            .await
    }

    /// Use sparingly: this is intended to be removed soon.
    pub async fn submit_with_id(&self, sub: Submission) -> ProtocolResult<()> {
        self.codex.submit_with_id(sub).await
    }

    pub async fn next_event(&self) -> ProtocolResult<Event> {
        self.codex.next_event().await
    }

    pub async fn agent_status(&self) -> AgentStatus {
        self.codex.agent_status().await
    }

    pub(crate) fn subscribe_status(&self) -> watch::Receiver<AgentStatus> {
        self.codex.agent_status.clone()
    }

    pub async fn usage_snapshot(
        &self,
        context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
    ) -> thread_service_api::LiveThreadUsageSnapshot {
        self.codex.session.usage_snapshot(context_usage_mode).await
    }

    pub async fn presentation_name(&self) -> Option<String> {
        self.codex.session.presentation_name().await
    }

    pub async fn presentation_identity(
        &self,
    ) -> thread_service_api::LiveThreadPresentationIdentity {
        self.codex.session.presentation_identity().await
    }

    /// Append a prebuilt message to the thread history without treating it as a user turn.
    ///
    /// If the thread already has an active turn, the message is queued as pending input for that
    /// turn. Otherwise it is queued at session scope and a regular turn is started so the agent
    /// can consume that pending input through the normal turn pipeline.
    pub async fn append_message(&self, message: ResponseItem) -> ProtocolResult<String> {
        let submission_id = uuid::Uuid::new_v4().to_string();
        let should_start_turn = self
            .codex
            .session
            .enqueue_async_input(PendingInputItem::from(message))
            .await;
        if should_start_turn {
            self.codex.session.maybe_start_turn_for_pending_work().await;
        }

        Ok(submission_id)
    }

    /// Append raw Responses API items to the thread's model-visible history.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn inject_conversation_items(&self, items: Vec<ResponseItem>) -> ProtocolResult<()> {
        if items.is_empty() {
            return Err(ProtocolErr::InvalidRequest(
                "items must not be empty".to_string(),
            ));
        }

        let turn_context = self.codex.session.new_default_turn().await?;
        if self.codex.session.reference_context_item().await.is_none() {
            self.codex
                .session
                .record_context_updates_and_set_reference_context_item(turn_context.as_ref())
                .await;
        }
        self.codex
            .session
            .record_conversation_items(turn_context.as_ref(), &items)
            .await;
        self.codex.session.flush_rollout().await?;
        Ok(())
    }

    #[expect(clippy::await_holding_invalid_type, reason = "the client-recovery lock serializes recovery recording against concurrent recoveries")]
    pub async fn record_client_recovery(
        &self,
        event: protocol::protocol::ClientRecoveryEvent,
    ) -> ProtocolResult<bool> {
        let _guard = self.client_recovery_lock.lock().await;
        let live_thread = self
            .codex
            .session
            .live_thread_for_persistence("record client recovery")
            .map_err(|err| ProtocolErr::Fatal(err.to_string()))?;
        let rollout_path = live_thread
            .local_rollout_path()
            .await
            .map_err(|err| ProtocolErr::Fatal(err.to_string()))?
            .ok_or_else(|| ProtocolErr::InvalidRequest("thread has no durable rollout".into()))?;
        for segment_path in rollout::segment_paths_for_rollout(&rollout_path)? {
            let (items, _, _) = rollout::RolloutRecorder::load_rollout_items(&segment_path).await?;
            for item in items {
                if let protocol::protocol::RolloutItem::EventMsg(EventMsg::ClientRecovery(existing)) =
                    item
                    && existing.recovery_id == event.recovery_id
                {
                    if existing == event {
                        return Ok(false);
                    }
                    return Err(ProtocolErr::InvalidRequest(format!(
                        "recoveryId {} already exists with a different payload",
                        event.recovery_id
                    )));
                }
            }
        }

        let event_msg = EventMsg::ClientRecovery(event.clone());
        live_thread
            .append_items(&[protocol::protocol::RolloutItem::EventMsg(event_msg.clone())])
            .await
            .map_err(|err| ProtocolErr::Fatal(err.to_string()))?;
        self.codex.session.flush_rollout().await?;
        self.codex
            .session
            .append_display_rollout_items(&[protocol::protocol::RolloutItem::EventMsg(
                event_msg.clone(),
            )])
            .await;
        self.codex
            .session
            .deliver_event_raw(Event {
                id: event.activation_id,
                msg: event_msg,
            })
            .await;
        Ok(true)
    }

    pub fn rollout_path(&self) -> Option<PathBuf> {
        self.rollout_path.clone()
    }

    pub fn session_configured(&self) -> SessionConfiguredEvent {
        self.session_configured.clone()
    }

    pub(crate) fn is_running(&self) -> bool {
        !self.codex.tx_sub.is_closed()
    }

    pub async fn guardian_trunk_rollout_path(&self) -> Option<PathBuf> {
        self.codex
            .session
            .guardian_review_session
            .trunk_rollout_path()
            .await
    }

    pub async fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreResult<StoredThreadHistory> {
        let live_thread = self
            .codex
            .session
            .live_thread_for_persistence("load history")
            .map_err(|err| ThreadStoreError::Internal {
                message: err.to_string(),
            })?;
        live_thread.load_history(include_archived).await
    }

    pub async fn live_display_snapshot(&self) -> thread_service_api::LiveThreadDisplaySnapshot {
        self.codex.session.live_display_snapshot().await
    }

    pub async fn update_thread_metadata(
        &self,
        patch: ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreResult<StoredThread> {
        let live_thread = self
            .codex
            .session
            .live_thread_for_persistence("update thread metadata")
            .map_err(|err| ThreadStoreError::Internal {
                message: err.to_string(),
            })?;
        let stored_thread = live_thread.update_metadata(patch, include_archived).await?;
        self.codex
            .session
            .replace_live_thread_presentation(
                crate::live_thread_presentation::presentation_from_stored_thread(&stored_thread),
            )
            .await;
        Ok(stored_thread)
    }

    pub async fn set_thread_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreResult<thread_store_api::ThreadTitleUpdate> {
        let live_thread = self
            .codex
            .session
            .live_thread_for_persistence("set thread title")
            .map_err(|err| ThreadStoreError::Internal {
                message: err.to_string(),
            })?;
        let update = live_thread
            .set_title_if_absent(title, include_archived)
            .await?;
        self.codex
            .session
            .replace_live_thread_presentation(
                crate::live_thread_presentation::presentation_from_stored_thread(&update.thread),
            )
            .await;
        Ok(update)
    }

    pub fn state_db(&self) -> Option<StateDbHandle> {
        self.codex.state_db()
    }

    pub async fn config_snapshot(&self) -> ThreadConfigSnapshot {
        self.codex.thread_config_snapshot().await
    }

    pub async fn config(&self) -> Arc<config_service::Config> {
        self.codex.session.get_config().await
    }

    /// Refresh the thread's layer-backed user config state from a caller-supplied
    /// config snapshot. Thread-scoped layers and session-static settings remain
    /// unchanged.
    pub async fn refresh_runtime_config(&self, next_config: config_service::Config) {
        self.codex.session.refresh_runtime_config(next_config).await;
    }

    pub async fn environment_selections(&self) -> Vec<TurnEnvironmentSelection> {
        self.codex.thread_environment_selections().await
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the MCP runtime read guard is intentionally held across the await so the server set cannot change mid-read"
    )]
    pub async fn read_mcp_resource(
        &self,
        server: &str,
        uri: &str,
    ) -> anyhow::Result<serde_json::Value> {
        let manager = self
            .codex
            .session
            .services
            .mcp_connection_manager
            .read()
            .await;
        let result = manager
            .read_resource(
                server,
                ReadResourceRequestParams {
                    uri: uri.to_string(),
                },
            )
            .await?;

        Ok(serde_json::to_value(result)?)
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the MCP runtime read guard is intentionally held across the await so the server set cannot change mid-call"
    )]
    pub async fn call_mcp_tool(
        &self,
        server: &str,
        tool: &str,
        arguments: Option<serde_json::Value>,
        meta: Option<serde_json::Value>,
    ) -> anyhow::Result<CallToolResult> {
        let manager = self
            .codex
            .session
            .services
            .mcp_connection_manager
            .read()
            .await;
        McpToolRuntime::call_tool(manager.as_ref(), server, tool, arguments, meta).await
    }

    pub fn enabled(&self, feature: Feature) -> bool {
        self.codex.enabled(feature)
    }

    pub async fn increment_out_of_band_elicitation_count(&self) -> ProtocolResult<u64> {
        let mut guard = self.out_of_band_elicitation_count.lock().await;
        let was_zero = *guard == 0;
        *guard = guard.checked_add(1).ok_or_else(|| {
            ProtocolErr::Fatal("out-of-band elicitation count overflowed".to_string())
        })?;

        if was_zero {
            self.codex
                .session
                .set_out_of_band_elicitation_pause_state(/*paused*/ true);
        }

        Ok(*guard)
    }

    pub async fn decrement_out_of_band_elicitation_count(&self) -> ProtocolResult<u64> {
        let mut guard = self.out_of_band_elicitation_count.lock().await;
        if *guard == 0 {
            return Err(ProtocolErr::InvalidRequest(
                "out-of-band elicitation count is already zero".to_string(),
            ));
        }

        *guard -= 1;
        let now_zero = *guard == 0;
        if now_zero {
            self.codex
                .session
                .set_out_of_band_elicitation_pause_state(/*paused*/ false);
        }

        Ok(*guard)
    }
}

impl thread_service_api::SessionCommandHandle for SessionThread {
    fn submit_op(
        &self,
        op: Op,
    ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
        self.submit(op)
    }

    fn submit_op_with_trace(
        &self,
        op: Op,
        trace: Option<W3cTraceContext>,
    ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
        self.submit_with_trace(op, trace)
    }

    fn submit_with_id(
        &self,
        submission: Submission,
    ) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        SessionThread::submit_with_id(self, submission)
    }

    fn shutdown(&self) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        self.shutdown_and_wait()
    }

    fn append_conversation_item(
        &self,
        item: ResponseItem,
    ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
        self.append_message(item)
    }
}

#[allow(clippy::manual_async_fn)]
impl thread_service_api::LiveThreadHandle for SessionThread {
    fn session_configured(&self) -> SessionConfiguredEvent {
        SessionThread::session_configured(self)
    }

    fn next_event(&self) -> impl std::future::Future<Output = ProtocolResult<Event>> + Send + '_ {
        SessionThread::next_event(self)
    }

    fn submit_thread_op(
        &self,
        op: Op,
    ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
        self.submit(op)
    }

    fn agent_status(&self) -> impl std::future::Future<Output = AgentStatus> + Send + '_ {
        SessionThread::agent_status(self)
    }

    fn runtime_thread_status(
        &self,
    ) -> impl std::future::Future<Output = ThreadRuntimeStatus> + Send + '_ {
        SessionThread::runtime_thread_status(self)
    }

    fn feature_enabled(&self, feature: Feature) -> bool {
        SessionThread::enabled(self, feature)
    }

    fn config_snapshot(
        &self,
    ) -> impl std::future::Future<Output = ThreadConfigSnapshot> + Send + '_ {
        SessionThread::config_snapshot(self)
    }

    fn guardian_trunk_rollout_path(
        &self,
    ) -> impl std::future::Future<Output = Option<PathBuf>> + Send + '_ {
        SessionThread::guardian_trunk_rollout_path(self)
    }

    fn set_app_server_client_info(
        &self,
        info: AppServerClientInfo,
    ) -> impl std::future::Future<Output = ConstraintResult<()>> + Send + '_ {
        SessionThread::set_app_server_client_info(
            self,
            info.app_server_client_name,
            info.app_server_client_version,
            info.mcp_elicitations_auto_deny,
        )
    }

    fn validate_turn_context_overrides(
        &self,
        overrides: ThreadTurnContextOverrides,
    ) -> impl std::future::Future<Output = ConstraintResult<()>> + Send + '_ {
        SessionThread::validate_turn_context_overrides(self, overrides)
    }

    fn apply_persisted_resume_metadata(
        &self,
        resume_config: thread_service_api::LiveThreadResumeConfig,
        cwd: AbsolutePathBuf,
        root_agent_role: Option<String>,
        root_agent_role_description: Option<String>,
        root_agent_role_instructions: Option<String>,
        root_applied_base_instructions: Option<String>,
        hooks_policy: thread_service_api::LiveThreadHooksPolicy,
    ) -> impl std::future::Future<Output = ConstraintResult<()>> + Send + '_ {
        let resume_config = resume_config
            .downcast::<Config>()
            .map(|config| (*config).clone())
            .map_err(|_| config_service::ConstraintError::InvalidValue {
                field_name: "resume_config",
                candidate: "opaque resume config".to_string(),
                allowed: "config_service::Config".to_string(),
                requirement_source: config_service::RequirementSource::Unknown,
            });
        async move {
            let resume_config = resume_config?;
            SessionThread::apply_persisted_resume_metadata(
                self,
                resume_config,
                cwd,
                root_agent_role,
                root_agent_role_description,
                root_agent_role_instructions,
                root_applied_base_instructions,
                hooks_policy,
            )
            .await
        }
    }

    fn usage_snapshot(
        &self,
        context_usage_mode: thread_service_api::LiveThreadContextUsageMode,
    ) -> impl std::future::Future<Output = thread_service_api::LiveThreadUsageSnapshot> + Send + '_
    {
        SessionThread::usage_snapshot(self, context_usage_mode)
    }

    fn load_history(
        &self,
        include_archived: bool,
    ) -> impl std::future::Future<Output = ThreadStoreResult<StoredThreadHistory>> + Send + '_ {
        SessionThread::load_history(self, include_archived)
    }

    fn shutdown_and_wait(&self) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        SessionThread::shutdown_and_wait(self)
    }

    fn wait_until_terminated(&self) -> impl std::future::Future<Output = ()> + Send + '_ {
        SessionThread::wait_until_terminated(self)
    }

    fn prepare_external_goal_mutation(&self) -> impl std::future::Future<Output = ()> + Send + '_ {
        SessionThread::prepare_external_goal_mutation(self)
    }

    fn apply_goal_resume_runtime_effects(
        &self,
    ) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        async move {
            SessionThread::apply_goal_resume_runtime_effects(self)
                .await
                .map_err(|err| ProtocolErr::Fatal(err.to_string()))
        }
    }

    fn continue_active_goal_if_idle(
        &self,
    ) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        async move {
            SessionThread::continue_active_goal_if_idle(self)
                .await
                .map_err(|err| ProtocolErr::Fatal(err.to_string()))
        }
    }

    fn apply_external_goal_set(
        &self,
        external_set: ExternalGoalSet,
    ) -> impl std::future::Future<Output = ()> + Send + '_ {
        SessionThread::apply_external_goal_set(self, external_set)
    }

    fn apply_external_goal_clear(&self) -> impl std::future::Future<Output = ()> + Send + '_ {
        SessionThread::apply_external_goal_clear(self)
    }

    fn increment_out_of_band_elicitation_count(
        &self,
    ) -> impl std::future::Future<Output = ProtocolResult<u64>> + Send + '_ {
        SessionThread::increment_out_of_band_elicitation_count(self)
    }

    fn decrement_out_of_band_elicitation_count(
        &self,
    ) -> impl std::future::Future<Output = ProtocolResult<u64>> + Send + '_ {
        SessionThread::decrement_out_of_band_elicitation_count(self)
    }
}
