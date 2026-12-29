use super::*;
use crate::memory_service_wiring::MemoryServiceHost;
use crate::request_processors::thread_processor::apply_stored_agent_metadata_to_loaded_thread;
use crate::request_processors::thread_processor::build_thread_from_snapshot;
use crate::request_processors::thread_processor::load_resume_config_with_live_layers_timed;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata_from_history;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata_from_live_config;
use crate::request_processors::thread_processor::persist_reconciled_thread_run_config;
use crate::request_processors::thread_processor::stored_thread_root_agent_metadata_with_persisted;
use crate::request_processors::thread_processor::stored_thread_session_source_with_agent_metadata;
use crate::request_processors::thread_processor::thread_processor_new_thread;
use crate::request_processors::thread_processor::thread_store_resume_read_error;
use crate::request_processors::thread_processor::set_app_server_client_info_via;
use model_service_api::SharedModelServiceApi;
use thread_service::NativeMemoryStartupConfigRuntime;
use thread_service::NativeThreadCreationRuntime;
use thread_service::NativeThreadEnvironmentRuntime;
use thread_service::NativeThreadSteerRuntime;
use thread_service_api::LiveThreadClientRecoveryRuntime;
use thread_service_api::LiveThreadCommandRuntime;
use thread_service_api::LiveThreadGoalRuntime;
use thread_service_api::LiveThreadHistoryRuntime;
use thread_service_api::LiveThreadInspectionRuntime;
use thread_service_api::LiveThreadListenerRuntime;
use thread_service_api::LiveThreadPresentationRuntime;
use thread_service_api::LiveThreadSkillWatchRuntime;
use thread_service_api::LiveThreadTurnRuntime;
use thread_service_api::LiveThreadUsageRuntime;
use thread_service_api::ThreadLifecycleRuntime;

#[path = "turn_recovery.rs"]
mod turn_recovery;

/// Opt-in handler phase timing for `turn/start`.
///
/// Gated by the performance-timings marker so a normal install pays only a
/// few `Instant::now()` calls and emits no events. Every lap is recorded even
/// when the request fails, so a slow error path is attributable too.
#[derive(Default)]
struct TurnStartPhases {
    enabled: bool,
    lap: Option<std::time::Instant>,
    // Only set after the request's thread id passes validation, so an invalid
    // `threadId` can never reach the performance log.
    thread_id: Option<String>,
    resume: ResumePhases,
    route: Option<std::time::Duration>,
    resume_lock: Option<std::time::Duration>,
    resume_load: Option<std::time::Duration>,
    client_info: Option<std::time::Duration>,
    prepare: Option<std::time::Duration>,
    snapshot: Option<std::time::Duration>,
    validate_overrides: Option<std::time::Duration>,
    listener: Option<std::time::Duration>,
    submit: Option<std::time::Duration>,
    post_submit: Option<std::time::Duration>,
}

#[derive(Default)]
struct ResumePhases {
    // `projected_repair` and `full_repair` cover a whole
    // `repair_or_resume_native_thread` call; the `*_ms` fields marked from
    // inside that call are nested sub-laps, not siblings to sum with it.
    lap: Option<std::time::Instant>,
    live_handle: Option<std::time::Duration>,
    projected_read: Option<std::time::Duration>,
    projected_repair: Option<std::time::Duration>,
    full_read: Option<std::time::Duration>,
    full_repair: Option<std::time::Duration>,
    state_db: Option<std::time::Duration>,
    live_config: Option<std::time::Duration>,
    merge: Option<std::time::Duration>,
    persist: Option<std::time::Duration>,
    refresh_snapshot: Option<std::time::Duration>,
    load_config: Option<std::time::Duration>,
    load_config_buckets: Option<crate::request_processors::thread_processor::ResumeConfigTimings>,
    apply_metadata: Option<std::time::Duration>,
    // `full_repair` covers the whole cold restore; these are its nested
    // sub-laps in call order.
    cold_display_input: Option<std::time::Duration>,
    cold_resume_thread: Option<std::time::Duration>,
    // Sub-laps of `cold_resume_thread`, filled by the thread service through
    // `RestoreTimings` (the same buckets the `thread/read` path collects).
    // All `None` unless the performance-timings gate is on, so a normal install
    // reads no clock inside the restore.
    cold_restore_preamble: Option<std::time::Duration>,
    cold_restore_probe: Option<std::time::Duration>,
    cold_restore_prepare: Option<std::time::Duration>,
    cold_restore_agent_path: Option<std::time::Duration>,
    cold_restore_spawn_thread: Option<std::time::Duration>,
    // Sub-laps of `cold_restore_spawn_thread`, filled by the thread service.
    // `None` unless the performance-timings gate is on; together they tile the lap.
    cold_restore_spawn_thread_live: Option<std::time::Duration>,
    cold_restore_spawn_thread_env: Option<std::time::Duration>,
    cold_restore_spawn_thread_codex_spawn: Option<std::time::Duration>,
    cold_restore_spawn_thread_finalize: Option<std::time::Duration>,
    cold_restore_spawn_thread_lifecycle: Option<std::time::Duration>,
    // Shared with the `session_spawn_phases` event emitted inside `Codex::spawn`
    // so the two lines can be correlated exactly.
    cold_restore_spawn_id: Option<String>,
    cold_restore_persist_metadata: Option<std::time::Duration>,
    cold_config_snapshot: Option<std::time::Duration>,
    cold_build_thread: Option<std::time::Duration>,
    cold_cache_usage: Option<std::time::Duration>,
    cold_prepare_display: Option<std::time::Duration>,
    cold_apply_display: Option<std::time::Duration>,
    cold_stored_agent_metadata: Option<std::time::Duration>,
    cold_upsert_thread: Option<std::time::Duration>,
}

fn take_lap(lap: &mut Option<std::time::Instant>) -> Option<std::time::Duration> {
    let started = (*lap)?;
    let now = std::time::Instant::now();
    *lap = Some(now);
    Some(now.duration_since(started))
}

fn mark(lap: &mut Option<std::time::Instant>, slot: &mut Option<std::time::Duration>) {
    *slot = take_lap(lap);
}

impl ResumePhases {
    /// The `cold_restore_spawn_thread_*` laps tile `cold_restore_spawn_thread`:
    /// they are the wrapper work around `Codex::spawn` (whose inner cost is the
    /// `session_spawn_phases` event). Guard that they never sum past the parent,
    /// which catches a lap whose `elapsed()` is taken too late and turns into
    /// "start to function end". `debug_assert!`, so inert in release builds.
    fn assert_spawn_thread_decomposition(&self) {
        let Some(parent) = self.cold_restore_spawn_thread else {
            return;
        };
        let segments = [
            self.cold_restore_spawn_thread_live,
            self.cold_restore_spawn_thread_env,
            self.cold_restore_spawn_thread_codex_spawn,
            self.cold_restore_spawn_thread_finalize,
            self.cold_restore_spawn_thread_lifecycle,
        ];
        let mut sum = std::time::Duration::ZERO;
        for segment in segments.into_iter().flatten() {
            sum += segment;
        }
        debug_assert!(
            sum <= parent,
            "cold_restore_spawn_thread_* sub-laps sum to {sum:?}, exceeding cold_restore_spawn_thread {parent:?}"
        );
    }
}

impl TurnStartPhases {
    fn start() -> Self {
        let enabled = model_service::performance_timings_enabled();
        Self {
            enabled,
            lap: enabled.then(std::time::Instant::now),
            ..Self::default()
        }
    }

    fn emit(&self, turn_path: &str, ok: bool) {
        if !self.enabled {
            return;
        }
        self.resume.assert_spawn_thread_decomposition();
        let thread_id = self.thread_id.as_deref();
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        // Single field set, level chosen by outcome: success is an INFO
        // diagnostic, failure stays WARN.
        macro_rules! emit_turn_start_phases {
            ($level:expr) => {
                tracing::event!(
                    target: "app_server.performance",
                    $level,
                    event = "turn_start_phases", rpc_method = "thread/input",
            thread_id, turn_path, ok,
            route_ms = ms(self.route),
            resume_lock_ms = ms(self.resume_lock),
            resume_load_ms = ms(self.resume_load),
            client_info_ms = ms(self.client_info),
            prepare_ms = ms(self.prepare),
            snapshot_ms = ms(self.snapshot),
            validate_overrides_ms = ms(self.validate_overrides),
            listener_ms = ms(self.listener),
            submit_ms = ms(self.submit),
            post_submit_ms = ms(self.post_submit),
            resume_live_handle_ms = ms(self.resume.live_handle),
            resume_projected_read_ms = ms(self.resume.projected_read),
            resume_projected_repair_ms = ms(self.resume.projected_repair),
            resume_full_read_ms = ms(self.resume.full_read),
            resume_full_repair_ms = ms(self.resume.full_repair),
            resume_state_db_ms = ms(self.resume.state_db),
            resume_live_config_ms = ms(self.resume.live_config),
            resume_merge_ms = ms(self.resume.merge),
            resume_persist_ms = ms(self.resume.persist),
            resume_refresh_snapshot_ms = ms(self.resume.refresh_snapshot),
            resume_load_config_ms = ms(self.resume.load_config),
            resume_cfg_provider_fallback_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.provider_fallback_check)
            ),
            resume_cfg_fallback_reload_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.fallback_reload)
            ),
            resume_cfg_load_for_cwd_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.load_for_cwd)
            ),
            resume_cfg_retain_live_flags_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.retain_live_flags)
            ),
            resume_cfg_total_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.total)
            ),
            resume_apply_metadata_ms = ms(self.resume.apply_metadata),
            resume_cold_display_input_ms = ms(self.resume.cold_display_input),
            resume_cold_resume_thread_ms = ms(self.resume.cold_resume_thread),
            // Sub-laps of `resume_cold_resume_thread_ms`, filled by the thread
            // service through `RestoreTimings`; `None` when the gate is off.
            resume_cold_restore_preamble_ms = ms(self.resume.cold_restore_preamble),
            resume_cold_restore_probe_ms = ms(self.resume.cold_restore_probe),
            resume_cold_restore_prepare_ms = ms(self.resume.cold_restore_prepare),
            resume_cold_restore_agent_path_ms = ms(self.resume.cold_restore_agent_path),
            resume_cold_restore_spawn_thread_ms = ms(self.resume.cold_restore_spawn_thread),
            // Sub-laps of `resume_cold_restore_spawn_thread_ms`, from the thread
            // service; they tile the wrapper around `Codex::spawn`.
            resume_cold_restore_spawn_thread_live_ms =
                ms(self.resume.cold_restore_spawn_thread_live),
            resume_cold_restore_spawn_thread_env_ms =
                ms(self.resume.cold_restore_spawn_thread_env),
            resume_cold_restore_spawn_thread_codex_spawn_ms =
                ms(self.resume.cold_restore_spawn_thread_codex_spawn),
            resume_cold_restore_spawn_thread_finalize_ms =
                ms(self.resume.cold_restore_spawn_thread_finalize),
            resume_cold_restore_spawn_thread_lifecycle_ms =
                ms(self.resume.cold_restore_spawn_thread_lifecycle),
            resume_cold_restore_spawn_id = self.resume.cold_restore_spawn_id.as_deref(),
            resume_cold_restore_persist_metadata_ms = ms(self.resume.cold_restore_persist_metadata),
            resume_cold_config_snapshot_ms = ms(self.resume.cold_config_snapshot),
            resume_cold_build_thread_ms = ms(self.resume.cold_build_thread),
            resume_cold_cache_usage_ms = ms(self.resume.cold_cache_usage),
            resume_cold_prepare_display_ms = ms(self.resume.cold_prepare_display),
            resume_cold_apply_display_ms = ms(self.resume.cold_apply_display),
            resume_cold_stored_agent_metadata_ms = ms(self.resume.cold_stored_agent_metadata),
            resume_cold_upsert_thread_ms = ms(self.resume.cold_upsert_thread),
            "turn start handler phase timing"
        );
            };
        }
        if ok {
            emit_turn_start_phases!(tracing::Level::INFO);
        } else {
            emit_turn_start_phases!(tracing::Level::WARN);
        }
    }
}

impl ResumePhases {
    fn begin(&mut self, enabled: bool) {
        if enabled && self.lap.is_none() {
            self.lap = Some(std::time::Instant::now());
        }
    }
}

/// Emits the phase event for every outcome, including handler errors.
fn finish_turn_start<T>(
    phases: TurnStartPhases,
    turn_path: &str,
    result: Result<T, JSONRPCErrorError>,
) -> Result<T, JSONRPCErrorError> {
    phases.emit(turn_path, result.is_ok());
    result
}

/// Identity facts the `turn/start` ack event needs to pair with
/// `response_first_visible_text_emit`.
///
/// Filled in only after the corresponding value actually exists: an invalid
/// `threadId` or a failure before submit leaves the field `None` rather than
/// guessing.
#[derive(Default)]
pub(crate) struct TurnStartObservation {
    pub(crate) thread_id: Option<String>,
    pub(crate) turn_id: Option<String>,
}

/// Build a model-visible inter-agent communication from client facts.
///
/// The client owns agent identity, but `author` / `recipient` are persisted as
/// `AgentPath` and must satisfy its absolute-path rules so the recorded
/// envelope can be read back from rollouts. The operation label is mapped
/// leniently. The envelope targets `thread_id`, so it is recorded as the
/// recipient thread; the sender thread id stays unknown because the client
/// owns that mapping.
fn build_client_inter_agent_communication(
    author: &str,
    recipient: &str,
    operation: &str,
    content: String,
    thread_id: ThreadId,
) -> Result<protocol::protocol::InterAgentCommunication, JSONRPCErrorError> {
    let author = protocol::AgentPath::from_client_label(author.to_string())
        .map_err(|err| invalid_request(format!("invalid inter-agent author: {err}")))?;
    let recipient = protocol::AgentPath::from_client_label(recipient.to_string())
        .map_err(|err| invalid_request(format!("invalid inter-agent recipient: {err}")))?;
    let operation = protocol::protocol::InterAgentOperation::from_client_label(operation);
    let mut communication = protocol::protocol::InterAgentCommunication::new(
        author,
        recipient,
        Vec::new(),
        content,
        operation,
    )
    .with_trigger_turn(true);
    communication.recipient_thread_id = Some(thread_id);
    Ok(communication)
}

/// Parses the request thread id and only then exposes it to the phase log, so
/// an invalid `threadId` can never be recorded.
fn parse_turn_start_thread_id(
    phases: &mut TurnStartPhases,
    raw: &str,
) -> Result<ThreadId, JSONRPCErrorError> {
    let thread_id = parse_thread_id(raw)?;
    phases.thread_id = Some(thread_id.to_string());
    Ok(thread_id)
}

#[derive(Clone)]
pub(crate) struct TurnRequestProcessor {
    auth_manager: Arc<AuthManager>,
    native_thread_creation: Arc<dyn NativeThreadCreationRuntime>,
    environment_runtime: Arc<dyn NativeThreadEnvironmentRuntime>,
    memory_startup_config_runtime: Arc<dyn NativeMemoryStartupConfigRuntime>,
    live_thread_inspection: Arc<dyn LiveThreadInspectionRuntime>,
    live_thread_history: Arc<dyn LiveThreadHistoryRuntime>,
    live_thread_presentation: Arc<dyn LiveThreadPresentationRuntime>,
    thread_lifecycle_runtime: Arc<dyn ThreadLifecycleRuntime>,
    live_thread_command: Arc<dyn LiveThreadCommandRuntime>,
    live_thread_client_recovery: Arc<dyn LiveThreadClientRecoveryRuntime>,
    native_thread_steer: Arc<dyn NativeThreadSteerRuntime>,
    live_thread_turn: Arc<dyn LiveThreadTurnRuntime>,
    live_thread_skill_watch: Arc<dyn LiveThreadSkillWatchRuntime>,
    live_thread_listener: Arc<dyn LiveThreadListenerRuntime>,
    live_thread_usage: Arc<dyn LiveThreadUsageRuntime>,
    live_thread_goal: Arc<dyn LiveThreadGoalRuntime>,
    memory_startup_host: Arc<dyn MemoryServiceHost>,
    model_service: SharedModelServiceApi,
    outgoing: Arc<OutgoingMessageSender>,
    analytics_events_client: AnalyticsEventsClient,
    arg0_paths: Arg0DispatchPaths,
    config: Arc<Config>,
    config_manager: ConfigManager,
    thread_store: Arc<dyn ThreadStore>,
    pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
    thread_state_manager: ThreadStateManager,
    thread_watch_manager: ThreadWatchManager,
    thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
    state_db: Option<StateDbHandle>,
    skills_watcher: Arc<SkillsWatcher>,
}

fn resolve_runtime_workspace_roots(
    workspace_roots: Vec<PathBuf>,
    base_cwd: &AbsolutePathBuf,
) -> Vec<AbsolutePathBuf> {
    let mut resolved_roots = Vec::new();
    for path in workspace_roots {
        let root = AbsolutePathBuf::resolve_path_against_base(path, base_cwd.as_path());
        if !resolved_roots.iter().any(|existing| existing == &root) {
            resolved_roots.push(root);
        }
    }
    resolved_roots
}

impl TurnRequestProcessor {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        auth_manager: Arc<AuthManager>,
        thread_service: Arc<ThreadService>,
        model_service: SharedModelServiceApi,
        outgoing: Arc<OutgoingMessageSender>,
        analytics_events_client: AnalyticsEventsClient,
        arg0_paths: Arg0DispatchPaths,
        config: Arc<Config>,
        config_manager: ConfigManager,
        thread_store: Arc<dyn ThreadStore>,
        pending_thread_unloads: Arc<Mutex<HashSet<ThreadId>>>,
        thread_state_manager: ThreadStateManager,
        thread_watch_manager: ThreadWatchManager,
        thread_lifecycle_locks: crate::thread_lifecycle_locks::ThreadLifecycleLocks,
        state_db: Option<StateDbHandle>,
        skills_watcher: Arc<SkillsWatcher>,
    ) -> Self {
        Self {
            auth_manager,
            native_thread_creation: thread_service.clone(),
            environment_runtime: thread_service.clone(),
            memory_startup_config_runtime: thread_service.clone(),
            live_thread_inspection: thread_service.clone(),
            live_thread_history: thread_service.clone(),
            live_thread_presentation: thread_service.clone(),
            thread_lifecycle_runtime: thread_service.clone(),
            live_thread_command: thread_service.clone(),
            live_thread_client_recovery: thread_service.clone(),
            native_thread_steer: thread_service.clone(),
            live_thread_turn: thread_service.clone(),
            live_thread_skill_watch: thread_service.clone(),
            live_thread_listener: thread_service.clone(),
            live_thread_usage: thread_service.clone(),
            live_thread_goal: thread_service.clone(),
            memory_startup_host: thread_service,
            model_service,
            outgoing,
            analytics_events_client,
            arg0_paths,
            config,
            config_manager,
            thread_store,
            pending_thread_unloads,
            thread_state_manager,
            thread_watch_manager,
            thread_lifecycle_locks,
            state_db,
            skills_watcher,
        }
    }

    pub(crate) async fn thread_client_recovery_record(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadClientRecoveryRecordParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_client_recovery_record_response_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
    }

    /// T69-61: `thread/input` is the entry point the Electron client-owned
    /// tools (`followup_task` etc.) await. Log its start/end and any slow
    /// handler at WARN so a wedge can be attributed to the handler instead of
    /// looking like a silent MCP client timeout.
    pub(crate) async fn thread_input(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadInputParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        turn_path: &mut &'static str,
        observation: &mut TurnStartObservation,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let started = std::time::Instant::now();
        let thread_id = params.thread_id.clone();
        let has_inter_agent = params
            .input
            .iter()
            .any(|item| matches!(item, app_server_protocol::UserInput::InterAgent { .. }));
        let queue_for_next_turn = params.queue_for_next_turn;
        let has_expected_turn_id = !params.expected_turn_id.is_empty();
        tracing::debug!(
            target: "app_server.performance",
            event = "thread_input_started",
            thread_id = %thread_id,
            has_inter_agent,
            queue_for_next_turn,
            has_expected_turn_id,
            "thread input handler started"
        );
        let result = self
            .thread_input_inner(
                request_id,
                params,
                app_server_client_name,
                app_server_client_version,
                turn_path,
                observation,
            )
            .await;
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let failed = result.is_err();
        if failed || elapsed_ms >= 2000.0 {
            tracing::warn!(
                target: "app_server.performance",
                event = "thread_input_slow",
                thread_id = %thread_id,
                elapsed_ms,
                failed,
                has_inter_agent,
                queue_for_next_turn,
                "slow thread input handler"
            );
        } else {
            tracing::debug!(
                target: "app_server.performance",
                event = "thread_input_finished",
                thread_id = %thread_id,
                elapsed_ms,
                failed,
                "thread input handler finished"
            );
        }
        result
    }

    async fn thread_input_inner(
        &self,
        request_id: ConnectionRequestId,
        mut params: ThreadInputParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        turn_path: &mut &'static str,
        observation: &mut TurnStartObservation,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let thread_id = params.thread_id.clone();
        let input = std::mem::take(&mut params.input);
        let queue_for_next_turn = params.queue_for_next_turn;
        let expected_turn_id = params.expected_turn_id.clone();
        // `thread/input` is the single "send this input" entry point. Inter-agent
        // envelopes are client-owned facts routed through `Op::InterAgentCommunication`;
        // everything else flows through the unified turn path below (inject into
        // the running turn or start a new one) unless `queueForNextTurn` parks it
        // on the idle next-turn queue.
        let (inter_agent_items, text_items): (Vec<_>, Vec<_>) = input
            .into_iter()
            .partition(|item| matches!(item, app_server_protocol::UserInput::InterAgent { .. }));
        if inter_agent_items.is_empty() && text_items.is_empty() {
            return Err(invalid_request("input must not be empty"));
        }
        let thread_uuid = parse_thread_id(&thread_id)?;
        // `thread/input` must reach a thread that the client still knows about
        // even after it was idle-unloaded. The turn path cold-loads inside
        // `turn_start_inner`; the inter-agent and queued paths cold-load here so
        // a delivery to an unloaded thread never surfaces a spurious
        // "thread not found".
        if !inter_agent_items.is_empty() {
            self.ensure_thread_loaded_for_input(thread_uuid).await?;
            // Inter-agent envelopes skip the turn path, so enforce the same
            // text bound here; otherwise a client could write an unbounded
            // `content` into the rollout and model context.
            let inter_agent_chars: usize = inter_agent_items
                .iter()
                .map(app_server_protocol::UserInput::text_char_count)
                .sum();
            if inter_agent_chars > MAX_USER_INPUT_TEXT_CHARS {
                return Err(Self::input_too_large_error(inter_agent_chars));
            }
            self.ensure_input_conversation_listener(
                thread_uuid,
                request_id.connection_id,
                "connection closed before inter-agent input",
            )
            .await?;
            for item in inter_agent_items {
                let app_server_protocol::UserInput::InterAgent {
                    author,
                    recipient,
                    operation,
                    content,
                } = item
                else {
                    unreachable!("partitioned to InterAgent");
                };
                let communication = build_client_inter_agent_communication(
                    &author, &recipient, &operation, content, thread_uuid,
                )?;
                self.live_thread_command
                    .submit_live_thread_op_with_trace(
                        thread_uuid,
                        Op::InterAgentCommunication { communication },
                        self.request_trace_context(&request_id).await,
                    )
                    .await
                    .map_err(|err| match err {
                        ProtocolErr::ThreadNotFound(thread_id) => {
                            thread_not_found_error(thread_id)
                        }
                        ProtocolErr::InvalidRequest(message) => invalid_request(message),
                        err => internal_error(format!(
                            "failed to deliver inter-agent input: {err}"
                        )),
                    })?;
            }
        }
        if text_items.is_empty() {
            // Inter-agent-only delivery starts no model turn.
            return Ok(Some(ThreadInputResponse { turn: None }.into()));
        }
        let turn = if queue_for_next_turn {
            // The queue path validates the input against the active turn and
            // owns the "stay unconsumed until the next turn" contract.
            self.ensure_thread_loaded_for_input(thread_uuid).await?;
            // An idle thread starts a turn immediately from queued input too,
            // so attach the listener before submit just like turn start.
            self.ensure_input_conversation_listener(
                thread_uuid,
                request_id.connection_id,
                "connection closed before queued input",
            )
            .await?;
            self.queue_input_inner(
                &request_id,
                thread_uuid,
                text_items,
                &expected_turn_id,
            )
            .await?
        } else if !expected_turn_id.is_empty() {
            // Decision A: an explicit `expectedTurnId` requests strict steer
            // semantics — inject into the named active turn and synchronously
            // surface NoActiveTurn / ExpectedTurnMismatch /
            // ActiveTurnNotSteerable. Without it, the default path is a plain
            // "send now" that injects or starts a turn.
            self.ensure_thread_loaded_for_input(thread_uuid).await?;
            self.strict_steer_inner(&request_id, thread_uuid, text_items, &expected_turn_id)
                .await?
        } else {
            // Rebuild the params carrying only the text items so the unified
            // turn path (resume lock, cold load + prewarm, override validation,
            // listener attach, `Op::UserInput[WithTurnContext]`) runs unchanged.
            // Cold-load first so an unknown thread still reports the
            // established "thread not found" error shape before turn start.
            self.ensure_thread_loaded_for_input(thread_uuid).await?;
            let mut turn_params = params;
            turn_params.input = text_items;
            let mut phases = TurnStartPhases::start();
            let result = self
                .turn_start_inner(
                    request_id.clone(),
                    turn_params,
                    app_server_client_name,
                    app_server_client_version,
                    turn_path,
                    observation,
                    &mut phases,
                )
                .await;
            finish_turn_start(phases, *turn_path, result)?
        };
        Ok(Some(ThreadInputResponse { turn: Some(turn) }.into()))
    }

    /// Strict steer for the explicit `expectedTurnId` path: inject into the
    /// named active turn and synchronously surface steer errors (no active turn,
    /// expected-turn mismatch, non-steerable active turn). Returns the active
    /// turn that received the input.
    async fn strict_steer_inner(
        &self,
        request_id: &ConnectionRequestId,
        thread_uuid: ThreadId,
        input: Vec<app_server_protocol::UserInput>,
        expected_turn_id: &str,
    ) -> Result<Turn, JSONRPCErrorError> {
        if let Err(error) = Self::validate_v2_input_limit(&input) {
            self.track_error_response(
                request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        self.outgoing
            .record_request_turn_id(request_id, expected_turn_id)
            .await;
        let mapped_items: Vec<CoreInputItem> =
            input.into_iter().map(V2UserInput::into_core).collect();
        let turn_id = self
            .native_thread_steer
            .steer_live_thread_input(
                thread_uuid,
                mapped_items,
                Some(expected_turn_id.to_string()),
                None,
                /*queue_for_next_turn*/ false,
            )
            .await
            .map_err(|err| match err {
                ProtocolErr::ThreadNotFound(thread_id) => thread_not_found_error(thread_id),
                err => internal_error(format!("failed to steer turn input: {err}")),
            })?
            .map_err(|err| self.map_steer_input_error(request_id, err))?;
        Ok(Self::build_in_progress_turn(turn_id))
    }

    /// Queues text input onto the thread's idle next-turn queue, returning the
    /// turn that now owns the queued input.
    async fn queue_input_inner(
        &self,
        request_id: &ConnectionRequestId,
        thread_uuid: ThreadId,
        input: Vec<app_server_protocol::UserInput>,
        expected_turn_id: &str,
    ) -> Result<Turn, JSONRPCErrorError> {
        if let Err(error) = Self::validate_v2_input_limit(&input) {
            self.track_error_response(
                request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        if !expected_turn_id.is_empty() {
            self.outgoing
                .record_request_turn_id(request_id, expected_turn_id)
                .await;
        }
        let mapped_items: Vec<CoreInputItem> =
            input.into_iter().map(V2UserInput::into_core).collect();
        let turn_id = self
            .native_thread_steer
            .steer_live_thread_input(
                thread_uuid,
                mapped_items,
                (!expected_turn_id.is_empty()).then(|| expected_turn_id.to_string()),
                None,
                /*queue_for_next_turn*/ true,
            )
            .await
            .map_err(|err| match err {
                ProtocolErr::ThreadNotFound(thread_id) => thread_not_found_error(thread_id),
                err => internal_error(format!("failed to queue turn input: {err}")),
            })?
            .map_err(|err| self.map_steer_input_error(request_id, err))?;
        Ok(Self::build_in_progress_turn(turn_id))
    }

    fn map_steer_input_error(
        &self,
        request_id: &ConnectionRequestId,
        err: SteerInputError,
    ) -> JSONRPCErrorError {
        let (message, data, error_type) = match err {
            SteerInputError::NoActiveTurn(_) => (
                "no active turn to steer".to_string(),
                None,
                Some(AnalyticsJsonRpcError::TurnSteer(
                    TurnSteerRequestError::NoActiveTurn,
                )),
            ),
            SteerInputError::ExpectedTurnMismatch { expected, actual } => (
                format!("expected active turn id `{expected}` but found `{actual}`"),
                None,
                Some(AnalyticsJsonRpcError::TurnSteer(
                    TurnSteerRequestError::ExpectedTurnMismatch,
                )),
            ),
            SteerInputError::ActiveTurnNotSteerable { turn_kind } => {
                let (message, turn_steer_error) = match turn_kind {
                    protocol::protocol::NonSteerableTurnKind::Compact => (
                        "cannot steer a compact turn".to_string(),
                        TurnSteerRequestError::NonSteerableCompact,
                    ),
                };
                let error = TurnError {
                    message: message.clone(),
                    codex_error_info: Some(ErrorInfo::ActiveTurnNotSteerable {
                        turn_kind: turn_kind.into(),
                    }),
                    additional_details: None,
                };
                let data = match serde_json::to_value(error) {
                    Ok(data) => Some(data),
                    Err(error) => {
                        tracing::error!(
                            ?error,
                            "failed to serialize active-turn-not-steerable turn error"
                        );
                        None
                    }
                };
                (
                    message,
                    data,
                    Some(AnalyticsJsonRpcError::TurnSteer(turn_steer_error)),
                )
            }
            SteerInputError::EmptyInput => (
                "input must not be empty".to_string(),
                None,
                Some(AnalyticsJsonRpcError::Input(InputError::Empty)),
            ),
        };
        let mut error = invalid_request(message);
        error.data = data;
        self.track_error_response(request_id, &error, error_type);
        error
    }

    pub(crate) async fn turn_interrupt(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnInterruptParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.turn_interrupt_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    fn track_error_response(
        &self,
        request_id: &ConnectionRequestId,
        error: &JSONRPCErrorError,
        error_type: Option<AnalyticsJsonRpcError>,
    ) {
        self.analytics_events_client.track_error_response(
            request_id.connection_id.0,
            request_id.request_id.clone(),
            error.clone(),
            error_type,
        );
    }

    fn normalize_turn_start_collaboration_mode(
        &self,
        mut collaboration_mode: CollaborationMode,
    ) -> CollaborationMode {
        if collaboration_mode.settings.developer_instructions.is_none()
            && let Some(instructions) = builtin_collaboration_mode_presets()
                .into_iter()
                .find(|preset| preset.mode == Some(collaboration_mode.mode))
                .and_then(|preset| preset.developer_instructions.flatten())
                .filter(|instructions| !instructions.is_empty())
        {
            collaboration_mode.settings.developer_instructions = Some(instructions);
        }

        collaboration_mode
    }

    pub(super) async fn request_trace_context(
        &self,
        request_id: &ConnectionRequestId,
    ) -> Option<protocol::protocol::W3cTraceContext> {
        self.outgoing.request_trace_context(request_id).await
    }

    fn input_too_large_error(actual_chars: usize) -> JSONRPCErrorError {
        let mut error = invalid_params(format!(
            "Input exceeds the maximum length of {MAX_USER_INPUT_TEXT_CHARS} characters."
        ));
        error.data = Some(serde_json::json!({
            "input_error_code": INPUT_TOO_LARGE_ERROR_CODE,
            "max_chars": MAX_USER_INPUT_TEXT_CHARS,
            "actual_chars": actual_chars,
        }));
        error
    }

    fn validate_v2_input_limit(items: &[V2UserInput]) -> Result<(), JSONRPCErrorError> {
        let actual_chars: usize = items.iter().map(V2UserInput::text_char_count).sum();
        if actual_chars > MAX_USER_INPUT_TEXT_CHARS {
            return Err(Self::input_too_large_error(actual_chars));
        }
        Ok(())
    }

    fn build_in_progress_turn(turn_id: String) -> Turn {
        Turn {
            id: turn_id,
            items: vec![].into(),
            items_view: TurnItemsView::NotLoaded,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the startup-resume guard is held across the turn-start sequence so a turn cannot start while the thread is still resuming; releasing it before the awaits would let a concurrent start observe a half-resumed thread"
    )]
    async fn turn_start_inner(
        &self,
        request_id: ConnectionRequestId,
        params: ThreadInputParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        turn_path: &mut &'static str,
        observation: &mut TurnStartObservation,
        phases: &mut TurnStartPhases,
    ) -> Result<Turn, JSONRPCErrorError> {
        if let Err(error) = Self::validate_v2_input_limit(&params.input) {
            self.track_error_response(
                &request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        let thread_id =
            parse_turn_start_thread_id(phases, &params.thread_id).inspect_err(|error| {
                self.track_error_response(&request_id, error, /*error_type*/ None);
            })?;
        observation.thread_id = Some(thread_id.to_string());
        let resume_lock = self
            .thread_state_manager
            .startup_resume_lock(thread_id)
            .await;
        let (mut resume_guard, waited) = match resume_lock.try_lock() {
            Ok(guard) => (guard, false),
            Err(_) => {
                let wait_started = std::time::Instant::now();
                let guard = tokio::time::timeout(THREAD_RESUME_LOCK_TIMEOUT, resume_lock.lock())
                    .await
                    .map_err(|_| {
                        tracing::warn!(
                            target: "app_server.performance",
                            event = "thread_resume_lock_timeout",
                            thread_id = %thread_id,
                            phase = "turn/start",
                            timeout_ms = THREAD_RESUME_LOCK_TIMEOUT.as_secs_f64() * 1000.0,
                            "timed out waiting for thread resume lock"
                        );
                        invalid_request("timed out waiting for thread resume")
                    })?;
                if wait_started.elapsed() >= THREAD_RESUME_LOCK_SLOW_WARN {
                    tracing::warn!(
                        target: "app_server.performance",
                        event = "thread_resume_lock_slow",
                        thread_id = %thread_id,
                        phase = "turn/start",
                        wait_ms = wait_started.elapsed().as_secs_f64() * 1000.0,
                        "waited for thread resume lock"
                    );
                }
                (guard, true)
            }
        };
        if waited {
            let has_started_turn = match self
                .thread_state_manager
                .existing_thread_state(thread_id)
                .await
            {
                Some(thread_state) => thread_state
                    .lock()
                    .await
                    .active_in_progress_turn_snapshot()
                    .is_some_and(|turn| turn.started_at.is_some()),
                None => false,
            };
            if *resume_guard || has_started_turn {
                return Err(invalid_request(
                    "a turn started while waiting for thread resume",
                ));
            }
        }
        mark(&mut phases.lap, &mut phases.resume_lock);
        if !waited
            || !self
                .live_thread_inspection
                .is_live_thread_loaded(thread_id)
                .await
        {
            *turn_path = self
                .ensure_persisted_native_thread_loaded(
                    thread_id,
                    self.request_trace_context(&request_id).await,
                    phases,
                    // A turn is about to run: schedule the background prewarm so
                    // the first model request does not pay tool construction on
                    // its critical path.
                    thread_service::StartupPrewarmPolicy::Schedule,
                )
                .await
                .inspect_err(|error| {
                    self.track_error_response(&request_id, error, /*error_type*/ None);
                })?;
        } else {
            if self
                .pending_thread_unloads
                .lock()
                .await
                .contains(&thread_id)
            {
                return Err(thread_closing_error(thread_id));
            }
            *turn_path = "joined_loaded";
        }
        // A turn is about to run. Cover both resume shapes here:
        //
        // - A cold restore scheduled the prewarm during session construction.
        // - A thread restored by `thread/read` was loaded with `Defer` and then
        //   took the live path above, where no session construction runs at
        //   all. Nothing else would schedule the prewarm for it.
        //
        // The helper is idempotent, so the cold path's prewarm is left intact.
        // A failure here is not fatal: the turn still builds its own tools.
        if let Err(err) = self
            .live_thread_turn
            .ensure_live_thread_startup_prewarm(thread_id)
            .await
        {
            tracing::warn!(
                thread_id = %thread_id,
                "failed to schedule MCP prewarm for turn: {err}"
            );
        }
        mark(&mut phases.lap, &mut phases.resume_load);
        self.set_app_server_client_info(
            thread_id,
            app_server_client_name,
            app_server_client_version,
        )
        .await
        .inspect_err(|error| {
            self.track_error_response(&request_id, error, /*error_type*/ None);
        })?;
        mark(&mut phases.lap, &mut phases.client_info);

        let collaboration_mode = params
            .collaboration_mode
            .map(|mode| self.normalize_turn_start_collaboration_mode(mode));
        let environment_selections =
            parse_environment_selections(params.environments, self.environment_runtime.as_ref())?;

        // Map protocol input items to core input items.
        let mapped_items: Vec<CoreInputItem> = params
            .input
            .into_iter()
            .map(V2UserInput::into_core)
            .collect();
        let turn_has_input = !mapped_items.is_empty();
        let runtime_workspace_roots_request = params.runtime_workspace_roots.clone();
        mark(&mut phases.lap, &mut phases.prepare);
        let snapshot = if params.permissions.is_some() || runtime_workspace_roots_request.is_some()
        {
            Some(
                self.live_thread_inspection
                    .live_thread_snapshot(thread_id)
                    .await
                    .map_err(|err| match err {
                        ProtocolErr::ThreadNotFound(thread_id) => {
                            thread_not_found_error(thread_id)
                        }
                        err => internal_error(format!("failed to load thread snapshot: {err}")),
                    })?
                    .config_snapshot,
            )
        } else {
            None
        };
        mark(&mut phases.lap, &mut phases.snapshot);

        let has_any_overrides = params.cwd.is_some()
            || runtime_workspace_roots_request.is_some()
            || params.approval_policy.is_some()
            || params.approvals_reviewer.is_some()
            || params.sandbox_policy.is_some()
            || params.permissions.is_some()
            || params.model.is_some()
            || params.model_provider.is_some()
            || params.service_tier.is_some()
            || params.effort.is_some()
            || params.summary.is_some()
            || collaboration_mode.is_some()
            || params.personality.is_some();

        if params.sandbox_policy.is_some() && params.permissions.is_some() {
            return Err(invalid_request(
                "`permissions` cannot be combined with `sandboxPolicy`",
            ));
        }

        let cwd = params.cwd;
        let runtime_workspace_roots = if let Some(workspace_roots) =
            runtime_workspace_roots_request.clone()
        {
            let Some(snapshot) = snapshot.as_ref() else {
                return Err(internal_error(
                    "turn/start runtime workspace roots missing thread snapshot",
                ));
            };
            let base_cwd = cwd
                .as_ref()
                .map(|cwd| AbsolutePathBuf::resolve_path_against_base(cwd, snapshot.cwd.as_path()))
                .unwrap_or_else(|| snapshot.cwd.clone());
            Some(resolve_runtime_workspace_roots(workspace_roots, &base_cwd))
        } else {
            None
        };
        let approval_policy = params.approval_policy.map(AskForApproval::to_core);
        let approvals_reviewer = params
            .approvals_reviewer
            .map(app_server_protocol::ApprovalsReviewer::to_core);
        let sandbox_policy = params.sandbox_policy.map(|p| p.to_core());
        let (permission_profile, active_permission_profile, profile_workspace_roots) =
            if let Some(permissions) = params.permissions {
                let Some(snapshot) = snapshot.as_ref() else {
                    return Err(internal_error(
                        "turn/start permission selection missing thread snapshot",
                    ));
                };
                let mut overrides = ConfigOverrides {
                    cwd: cwd.clone(),
                    workspace_roots: Some(runtime_workspace_roots_request.clone().unwrap_or_else(
                        || {
                            snapshot
                                .workspace_roots
                                .iter()
                                .map(AbsolutePathBuf::to_path_buf)
                                .collect()
                        },
                    )),
                    codex_linux_sandbox_exe: self.arg0_paths.codex_linux_sandbox_exe.clone(),
                    main_execve_wrapper_exe: self.arg0_paths.main_execve_wrapper_exe.clone(),
                    ..Default::default()
                };
                apply_permission_profile_selection_to_config_overrides(
                    &mut overrides,
                    Some(permissions),
                );
                let config = self
                    .config_manager
                    .load_for_cwd(
                        /*request_overrides*/ None,
                        overrides,
                        Some(snapshot.cwd.to_path_buf()),
                    )
                    .await
                    .map_err(|err| config_load_error(&err))?;
                // Startup config is allowed to fall back when requirements
                // disallow a configured profile. An explicit turn request
                // is different: reject it before accepting user input.
                if let Some(warning) = config.startup_warnings.iter().find(|warning| {
                    warning.contains("Configured value for `permission_profile` is disallowed")
                }) {
                    return Err(invalid_request(format!(
                        "invalid turn context override: {warning}"
                    )));
                }
                (
                    Some(config.permissions.permission_profile().clone()),
                    config.permissions.active_permission_profile(),
                    Some(config.permissions.profile_workspace_roots().to_vec()),
                )
            } else {
                (None, None, None)
            };
        let model = params.model;
        let model_provider = params.model_provider;
        let effort = params.effort.map(Some);
        let summary = params.summary;
        let service_tier = params.service_tier;
        let personality = params.personality;

        // If any overrides are provided, validate them synchronously so the
        // request can fail before accepting user input. The actual update is
        // still queued together with the input below to preserve submission order.
        if has_any_overrides {
            self.live_thread_turn
                .validate_live_thread_turn_context_overrides(
                    thread_id,
                    ThreadTurnContextOverrides {
                        cwd: cwd.clone(),
                        workspace_roots: runtime_workspace_roots.clone(),
                        approval_policy,
                        approvals_reviewer,
                        sandbox_policy: sandbox_policy.clone(),
                        permission_profile: permission_profile.clone(),
                        active_permission_profile: active_permission_profile.clone(),
                        profile_workspace_roots: profile_workspace_roots.clone(),
                        model_provider: model_provider.clone(),
                        model: model.clone(),
                        effort: effort.clone(),
                        summary,
                        service_tier: service_tier.clone(),
                        collaboration_mode: collaboration_mode.clone(),
                        personality,
                    },
                )
                .await
                .map_err(|err| match err {
                    ProtocolErr::ThreadNotFound(thread_id) => {
                        thread_not_found_error(thread_id)
                    }
                    ProtocolErr::InvalidRequest(message) => invalid_request(message),
                    err => {
                        internal_error(format!("failed to validate turn context override: {err}"))
                    }
                })?;
        }
        mark(&mut phases.lap, &mut phases.validate_overrides);

        // Lazy restore must consume the new turn's lifecycle events as well as
        // load its history. Attach before submit so even a fast completion can
        // replace the persisted interruption through the normal event path.
        match self
            .ensure_conversation_listener(thread_id, request_id.connection_id)
            .await?
        {
            EnsureConversationListenerResult::Attached => {}
            EnsureConversationListenerResult::ConnectionClosed => {
                return Err(invalid_request("connection closed before turn start"));
            }
        }
        mark(&mut phases.lap, &mut phases.listener);

        // Start the turn by submitting the user input. Return its submission id as turn_id.
        let turn_op = if has_any_overrides {
            Op::UserInputWithTurnContext {
                items: mapped_items,
                environments: environment_selections,
                final_output_json_schema: params.output_schema,
                responsesapi_client_metadata: params.responsesapi_client_metadata,
                cwd,
                workspace_roots: runtime_workspace_roots,
                profile_workspace_roots,
                approval_policy,
                approvals_reviewer,
                sandbox_policy,
                permission_profile,
                active_permission_profile,
                windows_sandbox_level: None,
                model,
                model_provider,
                effort,
                summary,
                service_tier,
                collaboration_mode,
                personality,
            }
        } else {
            Op::UserInput {
                items: mapped_items,
                environments: environment_selections,
                final_output_json_schema: params.output_schema,
                responsesapi_client_metadata: params.responsesapi_client_metadata,
            }
        };
        let turn_id = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                turn_op,
                self.request_trace_context(&request_id).await,
            )
            .await
            .map_err(|err| {
                let error = match err {
                    ProtocolErr::ThreadNotFound(thread_id) => {
                        thread_not_found_error(thread_id)
                    }
                    err => internal_error(format!("failed to start turn: {err}")),
                };
                self.track_error_response(&request_id, &error, /*error_type*/ None);
                error
            })?;
        observation.turn_id = Some(turn_id.clone());
        mark(&mut phases.lap, &mut phases.submit);
        // The runtime can acknowledge submission before publishing turn/started.
        // Joined callers must see the admitted input even in that interval.
        *resume_guard = true;
        drop(resume_guard);
        if turn_has_input {
            let config_snapshot = self
                .live_thread_inspection
                .live_thread_snapshot(thread_id)
                .await
                .map_err(|err| match err {
                    ProtocolErr::ThreadNotFound(thread_id) => {
                        thread_not_found_error(thread_id)
                    }
                    err => internal_error(format!("failed to load thread snapshot: {err}")),
                })?
                .config_snapshot;
            let thread_config = self
                .memory_startup_config_runtime
                .live_thread_memory_startup_config(thread_id)
                .await
                .map_err(|err| match err {
                    ProtocolErr::ThreadNotFound(thread_id) => {
                        thread_not_found_error(thread_id)
                    }
                    err => internal_error(format!("failed to load thread config: {err}")),
                })?;
            let runtime = Arc::new(
                crate::memory_service_wiring::AppServerMemoryStartupAdapter::new(
                    self.memory_startup_host.clone(),
                    self.model_service.clone(),
                    Arc::clone(&self.auth_manager),
                    thread_id,
                    config_snapshot.clone(),
                    Arc::clone(&thread_config),
                    self.state_db.clone(),
                ),
            );
            let settings = crate::memory_service_wiring::build_memory_startup_settings(
                thread_config.as_ref(),
                config_snapshot.session_source,
            );
            memory_service::start_memories_startup_task(
                runtime,
                Arc::clone(&self.auth_manager),
                thread_id,
                settings,
            );
        }

        self.outgoing
            .record_request_turn_id(&request_id, &turn_id)
            .await;
        mark(&mut phases.lap, &mut phases.post_submit);
        Ok(Self::build_in_progress_turn(turn_id))
    }

    async fn set_app_server_client_info(
        &self,
        thread_id: ThreadId,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<(), JSONRPCErrorError> {
        set_app_server_client_info_via(
            self.live_thread_command.as_ref(),
            thread_id,
            app_server_client_name,
            app_server_client_version,
        )
        .await
    }


    async fn turn_interrupt_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnInterruptParams,
    ) -> Result<Option<TurnInterruptResponse>, JSONRPCErrorError> {
        let TurnInterruptParams { thread_id, turn_id } = params;
        let is_startup_interrupt = turn_id.is_empty();

        let thread_uuid = parse_thread_id(&thread_id)?;

        // Record turn interrupts so we can reply when TurnAborted arrives. Startup
        // interrupts do not have a turn and are acknowledged after submission.
        if !is_startup_interrupt {
            let is_running = matches!(
                self.thread_lifecycle_runtime
                    .live_thread_agent_status(thread_uuid)
                    .await
                    .map_err(|err| match err {
                        ProtocolErr::ThreadNotFound(thread_id) => {
                            thread_not_found_error(thread_id)
                        }
                        err => internal_error(format!("failed to read thread status: {err}")),
                    })?,
                AgentStatus::Running
            );
            // Observation-only threads must not allocate a state entry: only a
            // running thread without an existing entry (a legitimate interrupt
            // target) creates one to park the pending reply.
            let thread_state = match self
                .thread_state_manager
                .existing_thread_state(thread_uuid)
                .await
            {
                Some(thread_state) => thread_state,
                None if is_running => self.thread_state_manager.thread_state(thread_uuid).await,
                None => return Err(invalid_request("no active turn to interrupt")),
            };
            {
                let mut thread_state = thread_state.lock().await;
                if let Some(active_turn) = thread_state.active_turn_snapshot() {
                    if active_turn.id != turn_id {
                        return Err(invalid_request(format!(
                            "expected active turn id {turn_id} but found {}",
                            active_turn.id
                        )));
                    }
                } else if thread_state.last_terminal_turn_id.as_deref() == Some(turn_id.as_str())
                    || !is_running
                {
                    return Err(invalid_request("no active turn to interrupt"));
                }
                thread_state.push_pending_interrupt(request_id.clone());
            }

            self.outgoing
                .record_request_turn_id(request_id, &turn_id)
                .await;
        }

        // Submit the interrupt. Turn interrupts respond upon TurnAborted; startup
        // interrupts respond here because startup cancellation has no turn event.
        match self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_uuid,
                Op::Interrupt,
                self.request_trace_context(request_id).await,
            )
            .await
        {
            Ok(_) if is_startup_interrupt => Ok(Some(TurnInterruptResponse {})),
            Ok(_) => Ok(None),
            Err(ProtocolErr::ThreadNotFound(thread_id)) => {
                if !is_startup_interrupt {
                    if let Some(thread_state) = self
                        .thread_state_manager
                        .existing_thread_state(thread_uuid)
                        .await
                    {
                        let mut thread_state = thread_state.lock().await;
                        thread_state
                            .pending_interrupts
                            .retain(|pending_request_id| pending_request_id != request_id);
                    }
                }
                Err(thread_not_found_error(thread_id))
            }
            Err(err) => {
                if !is_startup_interrupt {
                    if let Some(thread_state) = self
                        .thread_state_manager
                        .existing_thread_state(thread_uuid)
                        .await
                    {
                        let mut thread_state = thread_state.lock().await;
                        thread_state
                            .pending_interrupts
                            .retain(|pending_request_id| pending_request_id != request_id);
                    }
                }
                let interrupt_target = if is_startup_interrupt {
                    "startup"
                } else {
                    "turn"
                };
                Err(internal_error(format!(
                    "failed to interrupt {interrupt_target}: {err}"
                )))
            }
        }
    }

    fn listener_task_context(&self) -> ListenerTaskContext {
        ListenerTaskContext {
            live_thread_listener: self.live_thread_listener.clone(),
            live_thread_inspection: self.live_thread_inspection.clone(),
            live_thread_history: self.live_thread_history.clone(),
            live_thread_presentation: self.live_thread_presentation.clone(),
            thread_lifecycle_runtime: self.thread_lifecycle_runtime.clone(),
            live_thread_command: self.live_thread_command.clone(),
            live_thread_usage: self.live_thread_usage.clone(),
            live_thread_goal: self.live_thread_goal.clone(),
            live_thread_skill_watch: self.live_thread_skill_watch.clone(),
            thread_state_manager: self.thread_state_manager.clone(),
            outgoing: Arc::clone(&self.outgoing),
            pending_thread_unloads: Arc::clone(&self.pending_thread_unloads),
            thread_watch_manager: self.thread_watch_manager.clone(),
            thread_lifecycle_locks: self.thread_lifecycle_locks.clone(),
            close_agent_archive: Some(super::thread_processor::CloseAgentArchiveDeps {
                archive: super::thread_processor::ThreadArchiveDeps {
                    live_thread_inspection: self.live_thread_inspection.clone(),
                    thread_lifecycle_runtime: self.thread_lifecycle_runtime.clone(),
                    outgoing: Arc::clone(&self.outgoing),
                    pending_thread_unloads: Arc::clone(&self.pending_thread_unloads),
                    thread_state_manager: self.thread_state_manager.clone(),
                    thread_watch_manager: self.thread_watch_manager.clone(),
                },
                thread_store: Arc::clone(&self.thread_store),
                thread_lifecycle_locks: self.thread_lifecycle_locks.clone(),
            }),
            codex_home: self.config.codex_home.to_path_buf(),
            skills_watcher: Arc::clone(&self.skills_watcher),
            thread_idle_unload_delay: Duration::from_secs(self.config.thread_idle_unload_sec),
        }
    }

    pub(super) async fn ensure_conversation_listener(
        &self,
        conversation_id: ThreadId,
        connection_id: ConnectionId,
    ) -> Result<EnsureConversationListenerResult, JSONRPCErrorError> {
        super::thread_lifecycle::ensure_conversation_listener(
            self.listener_task_context(),
            conversation_id,
            connection_id,
        )
        .await
    }

    async fn ensure_input_conversation_listener(
        &self,
        conversation_id: ThreadId,
        connection_id: ConnectionId,
        connection_closed_message: &'static str,
    ) -> Result<(), JSONRPCErrorError> {
        // Input paths that can wake an idle/cold thread outside turn_start_inner
        // must attach before submit so TurnStarted/TurnComplete reach
        // thread_watch_manager and broadcast status immediately.
        match self
            .ensure_conversation_listener(conversation_id, connection_id)
            .await?
        {
            EnsureConversationListenerResult::Attached => Ok(()),
            EnsureConversationListenerResult::ConnectionClosed => {
                Err(invalid_request(connection_closed_message))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// The outer spawn-thread laps tile `cold_restore_spawn_thread`; a valid
    /// decomposition (sum at or below the parent) must pass.
    #[test]
    fn spawn_thread_decomposition_holds_within_parent() {
        let mut phases = super::TurnStartPhases::default();
        phases.resume.cold_restore_spawn_thread = Some(std::time::Duration::from_millis(400));
        phases.resume.cold_restore_spawn_thread_live = Some(std::time::Duration::from_millis(1));
        phases.resume.cold_restore_spawn_thread_env = Some(std::time::Duration::from_millis(1));
        phases.resume.cold_restore_spawn_thread_codex_spawn =
            Some(std::time::Duration::from_millis(300));
        phases.resume.cold_restore_spawn_thread_finalize =
            Some(std::time::Duration::from_millis(90));
        phases.resume.cold_restore_spawn_thread_lifecycle =
            Some(std::time::Duration::from_millis(5));
        phases.resume.assert_spawn_thread_decomposition();
    }

    /// A late `elapsed()` inflates a sub-lap past the parent; the guard must
    /// reject it rather than let it masquerade as a hotspot.
    #[test]
    #[should_panic(expected = "exceeding cold_restore_spawn_thread")]
    fn spawn_thread_decomposition_rejects_overflow() {
        let mut phases = super::TurnStartPhases::default();
        phases.resume.cold_restore_spawn_thread = Some(std::time::Duration::from_millis(100));
        phases.resume.cold_restore_spawn_thread_codex_spawn =
            Some(std::time::Duration::from_millis(80));
        phases.resume.cold_restore_spawn_thread_finalize =
            Some(std::time::Duration::from_millis(40));
        phases.resume.assert_spawn_thread_decomposition();
    }

    #[derive(Default, Clone)]
    struct CapturedEvents(std::sync::Arc<std::sync::Mutex<Vec<CapturedEvent>>>);

    struct CapturedEvent {
        fields: std::collections::BTreeMap<String, String>,
        level: tracing::Level,
    }

    impl CapturedEvents {
        fn phase_events(&self) -> Vec<CapturedEvent> {
            std::mem::take(&mut *self.0.lock().unwrap())
        }
    }

    impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for CapturedEvents {
        fn on_event(
            &self,
            event: &tracing::Event<'_>,
            _ctx: tracing_subscriber::layer::Context<'_, S>,
        ) {
            if event.metadata().target() != "app_server.performance" {
                return;
            }
            #[derive(Default)]
            struct Fields(std::collections::BTreeMap<String, String>);
            impl tracing::field::Visit for Fields {
                fn record_debug(
                    &mut self,
                    field: &tracing::field::Field,
                    value: &dyn std::fmt::Debug,
                ) {
                    self.0.insert(field.name().into(), format!("{value:?}"));
                }
                fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                    self.0.insert(field.name().into(), value.to_string());
                }
            }
            let mut fields = Fields::default();
            event.record(&mut fields);
            if fields.0.get("event").map(String::as_str) == Some("turn_start_phases") {
                self.0.lock().unwrap().push(CapturedEvent {
                    fields: fields.0,
                    level: *event.metadata().level(),
                });
            }
        }
    }

    fn capture_events<T>(run: impl FnOnce() -> T) -> (T, Vec<CapturedEvent>) {
        use tracing_subscriber::layer::SubscriberExt;
        let captured = CapturedEvents::default();
        let subscriber = tracing_subscriber::registry().with(captured.clone());
        let value = tracing::subscriber::with_default(subscriber, run);
        (value, captured.phase_events())
    }

    #[test]
    fn turn_start_phase_timing_is_silent_when_the_gate_is_off() {
        let mut phases = super::TurnStartPhases::default();
        assert!(!phases.enabled);
        assert!(
            super::take_lap(&mut phases.lap).is_none(),
            "a disabled timer must not record laps"
        );
        super::mark(&mut phases.lap, &mut phases.route);
        assert!(phases.route.is_none());

        let (result, events) =
            capture_events(|| super::finish_turn_start::<()>(phases, "loaded_projected", Ok(())));
        assert!(result.is_ok());
        assert!(events.is_empty(), "the disabled gate must emit no events");
    }

    /// `TurnStartPhases::start()` must follow the cheap performance-timings gate,
    /// not the provider-phase gate, so `turn_start_phases` stays observable while
    /// the expensive provider diagnostics are off.
    #[test]
    #[serial_test::serial(app_server_tracing)]
    fn turn_start_phases_start_follows_the_timings_gate_not_the_provider_gate() {
        struct ResetGate(std::path::PathBuf);
        impl Drop for ResetGate {
            fn drop(&mut self) {
                let _ = std::fs::remove_file(self.0.join("diagnostics/performance-timings.flag"));
                model_service::initialize_performance_timings(&self.0);
            }
        }
        let home = tempfile::tempdir().expect("temp home");
        let flag = home.path().join("diagnostics/performance-timings.flag");
        std::fs::create_dir_all(flag.parent().expect("flag parent")).expect("flag dir");
        let _reset = ResetGate(home.path().to_path_buf());

        // The provider gate must be off for the whole test so we prove the
        // cheap timing event does not depend on it.
        assert!(
            !model_service::ProviderPhase::enabled(),
            "provider gate must be off; the timings event must not rely on it"
        );

        // timings off -> start() records no lap and stays silent.
        model_service::initialize_performance_timings(home.path());
        let phases = super::TurnStartPhases::start();
        assert!(!phases.enabled, "timings off must disable the phase clock");
        assert!(phases.lap.is_none());

        // timings on -> start() records a lap; the emitted event is INFO under
        // app_server.performance even though the provider gate is untouched.
        std::fs::write(&flag, b"1").expect("write flag");
        model_service::initialize_performance_timings(home.path());
        let mut phases = super::TurnStartPhases::start();
        assert!(phases.enabled, "timings on must enable the phase clock");
        assert!(phases.lap.is_some());
        phases.thread_id = Some("thread-1".to_string());
        let (_, events) =
            capture_events(|| super::finish_turn_start::<()>(phases, "loaded_projected", Ok(())));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["event"], "turn_start_phases");
        assert_eq!(events[0].level, tracing::Level::INFO);
    }

    #[test]
    fn turn_start_phase_timing_emits_one_attributed_event_when_enabled() {
        let mut phases = super::TurnStartPhases {
            enabled: true,
            lap: Some(std::time::Instant::now()),
            thread_id: Some("thread-1".to_string()),
            ..Default::default()
        };
        phases.resume.begin(/*enabled*/ true);
        super::mark(&mut phases.lap, &mut phases.resume_lock);
        super::mark(&mut phases.resume.lap, &mut phases.resume.projected_read);
        // Cold sub-laps use their own request-local lap; a disabled gate must
        // leave them unset and read no clock.
        let mut cold_lap = phases.enabled.then(std::time::Instant::now);
        super::mark(&mut cold_lap, &mut phases.resume.cold_resume_thread);
        // Sub-laps of `cold_resume_thread`, normally filled from the thread
        // service's `RestoreTimings`; emitted under their own `resume_cold_*`
        // keys on the same event line.
        phases.resume.cold_restore_preamble = Some(std::time::Duration::from_micros(5));
        phases.resume.cold_restore_probe = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_prepare = Some(std::time::Duration::from_micros(6));
        phases.resume.cold_restore_agent_path = Some(std::time::Duration::from_micros(2));
        phases.resume.cold_restore_spawn_thread = Some(std::time::Duration::from_micros(8));
        // Outer spawn-thread laps and the shared spawn id are emitted under
        // their own `resume_cold_restore_spawn_thread_*` keys on the same line.
        phases.resume.cold_restore_spawn_thread_live = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_env = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_codex_spawn =
            Some(std::time::Duration::from_micros(3));
        phases.resume.cold_restore_spawn_thread_finalize =
            Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_lifecycle =
            Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_id = Some("spawn-id-1".to_string());
        phases.resume.cold_restore_persist_metadata = Some(std::time::Duration::from_micros(4));
        super::mark(&mut cold_lap, &mut phases.resume.cold_apply_display);
        super::mark(&mut cold_lap, &mut phases.resume.cold_stored_agent_metadata);

        let (_, events) =
            capture_events(|| super::finish_turn_start::<()>(phases, "loaded_projected", Ok(())));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["event"], "turn_start_phases");
        assert_eq!(events[0].fields["rpc_method"], "thread/input");
        assert_eq!(events[0].fields["turn_path"], "loaded_projected");
        assert_eq!(events[0].fields["thread_id"], "thread-1");
        assert_eq!(events[0].fields["ok"], "true");
        assert_eq!(
            events[0].level,
            tracing::Level::INFO,
            "a successful turn/start timing diagnostic is logged at INFO"
        );
        let cold_ms = events[0].fields["resume_cold_resume_thread_ms"]
            .parse::<f64>()
            .expect("cold sub-lap must be emitted under its own resume_cold_* key");
        assert!(cold_ms >= 0.0);
        for key in [
            "resume_cold_restore_preamble_ms",
            "resume_cold_restore_probe_ms",
            "resume_cold_restore_prepare_ms",
            "resume_cold_restore_agent_path_ms",
            "resume_cold_restore_spawn_thread_ms",
            "resume_cold_restore_spawn_thread_live_ms",
            "resume_cold_restore_spawn_thread_env_ms",
            "resume_cold_restore_spawn_thread_codex_spawn_ms",
            "resume_cold_restore_spawn_thread_finalize_ms",
            "resume_cold_restore_spawn_thread_lifecycle_ms",
            "resume_cold_restore_persist_metadata_ms",
        ] {
            events[0].fields[key]
                .parse::<f64>()
                .unwrap_or_else(|_| panic!("cold restore sub-lap {key} must be emitted"));
        }
        assert_eq!(
            events[0].fields["resume_cold_restore_spawn_id"], "spawn-id-1",
            "the shared spawn id must be emitted verbatim"
        );
        // Emission coverage only: both cold keys exist and are independently
        // parseable. Which work each lap encloses is a code-review invariant,
        // not something this synthetic timing test can prove.
        let apply_ms = events[0].fields["resume_cold_apply_display_ms"]
            .parse::<f64>()
            .expect("display apply must be timed separately");
        let metadata_ms = events[0].fields["resume_cold_stored_agent_metadata_ms"]
            .parse::<f64>()
            .expect("stored agent metadata must have its own lap");
        assert!(apply_ms >= 0.0 && metadata_ms >= 0.0);
    }

    #[test]
    fn turn_start_phase_timing_still_emits_when_the_handler_fails() {
        let phases = super::TurnStartPhases {
            enabled: true,
            lap: Some(std::time::Instant::now()),
            thread_id: Some("thread-1".to_string()),
            ..Default::default()
        };

        let (result, events) = capture_events(|| {
            super::finish_turn_start::<()>(
                phases,
                "unclassified",
                Err(super::invalid_request("boom")),
            )
        });
        assert!(result.is_err(), "the handler error must still propagate");
        assert_eq!(events.len(), 1, "failed requests must stay attributable");
        assert_eq!(events[0].fields["ok"], "false");
        assert_eq!(
            events[0].level,
            tracing::Level::WARN,
            "a failed turn/start timing diagnostic stays at WARN"
        );
    }

    #[test]
    fn turn_start_phase_timing_never_logs_an_unvalidated_thread_id() {
        let mut phases = super::TurnStartPhases {
            enabled: true,
            lap: Some(std::time::Instant::now()),
            ..Default::default()
        };

        let (parsed, events) = capture_events(|| {
            let parsed = super::parse_turn_start_thread_id(&mut phases, "not-a-thread-id");
            super::finish_turn_start::<()>(phases, "unclassified", parsed.map(|_| ()))
        });
        assert!(parsed.is_err(), "an invalid thread id must be rejected");
        assert_eq!(events.len(), 1);
        assert!(
            !events[0].fields.contains_key("thread_id"),
            "an invalid thread id must not reach the performance log"
        );
    }
}
