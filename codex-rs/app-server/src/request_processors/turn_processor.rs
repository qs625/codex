use super::*;
use crate::memory_service_wiring::MemoryServiceHost;
use crate::request_processors::thread_processor::apply_stored_agent_metadata_to_loaded_thread;
use crate::request_processors::thread_processor::build_thread_from_snapshot;
use crate::request_processors::thread_processor::external_thread_startup_config;
use crate::request_processors::thread_processor::load_resume_config_for_agent_role;
use crate::request_processors::thread_processor::load_resume_config_for_agent_role_with_live_layers_timed;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata_from_history;
use crate::request_processors::thread_processor::merge_persisted_resume_metadata_from_live_config;
use crate::request_processors::thread_processor::native_agent_role_for_resume;
use crate::request_processors::thread_processor::persist_reconciled_thread_run_config;
use crate::request_processors::thread_processor::compact_native_turn_resume_display_input;
use crate::request_processors::thread_processor::prepare_persisted_display_projection_owned;
use crate::request_processors::thread_processor::thread_id_for_display_projection;
use crate::request_processors::thread_processor::stored_thread_root_agent_metadata_with_persisted;
use crate::request_processors::thread_processor::stored_thread_session_source_with_agent_metadata;
use crate::request_processors::thread_processor::thread_processor_new_thread;
use crate::request_processors::thread_processor::thread_store_resume_read_error;
use crate::request_processors::thread_processor::unsupported_external_root_active_op;
use model_service_api::SharedModelServiceApi;
use thread_service::NativeDetachedReviewRuntime;
use thread_service::NativeMemoryStartupConfigRuntime;
use thread_service::NativeThreadCreationRuntime;
use thread_service::NativeThreadEnvironmentRuntime;
use thread_service::NativeThreadSteerRuntime;
use thread_service_api::AppServerClientInfo;
use thread_service_api::ExternalThreadInputRoute;
use thread_service_api::ExternalThreadRuntime;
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
    cold_restore_spawn_thread_permit: Option<std::time::Duration>,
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

/// Output of the offloaded cold display projection.
struct OffloadedDisplayProjection {
    thread: Thread,
    cache_usage: Option<std::time::Duration>,
    prepare_display: Option<std::time::Duration>,
    apply_display: Option<std::time::Duration>,
}

/// Run the cold resume display projection on the blocking pool.
///
/// The cache-usage replay, the owned display projection, and its apply are all
/// synchronous CPU over the whole history. The owned `thread` and
/// `display_input` are moved into the blocking task (no clone) and the mutated
/// thread is moved back out. The three sub-laps are measured inside the task
/// only when `measure` is set, so a normal install reads no clock.
///
/// A projection panic is re-raised via `resume_unwind` so it stays as
/// observable as the previous inline run; a cancelled task aborts loudly rather
/// than silently dropping the thread.
async fn apply_owned_display_projection_blocking(
    mut thread: Thread,
    display_input: Vec<protocol::protocol::RolloutItem>,
    measure: bool,
) -> OffloadedDisplayProjection {
    let join = tokio::task::spawn_blocking(move || {
        let cache_usage_started = measure.then(std::time::Instant::now);
        crate::request_processors::apply_thread_cache_usage_from_rollout_items(
            &mut thread,
            &display_input,
        );
        let cache_usage = cache_usage_started.map(|started| started.elapsed());
        let prepare_started = measure.then(std::time::Instant::now);
        let display_projection = prepare_persisted_display_projection_owned(
            thread_id_for_display_projection(&thread),
            display_input,
        );
        let prepare_display = prepare_started.map(|started| started.elapsed());
        let apply_started = measure.then(std::time::Instant::now);
        display_projection.apply(&mut thread);
        let apply_display = apply_started.map(|started| started.elapsed());
        OffloadedDisplayProjection {
            thread,
            cache_usage,
            prepare_display,
            apply_display,
        }
    });
    match join.await {
        Ok(projection) => projection,
        Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
        Err(err) => panic!("cold display projection task was cancelled: {err}"),
    }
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
            self.cold_restore_spawn_thread_permit,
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
                    event = "turn_start_phases", rpc_method = "turn/start",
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
            resume_cfg_apply_role_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.apply_role)
            ),
            resume_cfg_total_ms = ms(
                self.resume.load_config_buckets.as_ref().and_then(|t| t.total)
            ),
            resume_cfg_role_load_layer_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.load_role_layer)
            ),
            resume_cfg_role_clone_config_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.clone_config)
            ),
            resume_cfg_role_build_stack_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.build_layer_stack)
            ),
            resume_cfg_role_resolved_profile_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.resolved_profile_layer)
            ),
            resume_cfg_role_resolved_profile_deser_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.resolved_profile_deserialize)
            ),
            resume_cfg_role_deser_effective_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.deserialize_effective)
            ),
            resume_cfg_role_load_with_stack_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.load_with_layer_stack)
            ),
            resume_cfg_role_total_ms = ms(
                self.resume.load_config_buckets.as_ref()
                    .and_then(|t| t.role.as_ref())
                    .and_then(|r| r.total)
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
            resume_cold_restore_spawn_thread_permit_ms =
                ms(self.resume.cold_restore_spawn_thread_permit),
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

/// Parses the request thread id and only then exposes it to the phase log, so
/// an invalid `threadId` can never be recorded.
fn parse_turn_start_thread_id(
    phases: &mut TurnStartPhases,
    raw: &str,
) -> Result<ThreadId, JSONRPCErrorError> {
    let thread_id = ThreadId::from_string(raw)
        .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
    phases.thread_id = Some(thread_id.to_string());
    Ok(thread_id)
}

#[derive(Clone)]
pub(crate) struct TurnRequestProcessor {
    auth_manager: Arc<AuthManager>,
    detached_review_runtime: Arc<dyn NativeDetachedReviewRuntime>,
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
    external_thread_runtime: Arc<dyn ExternalThreadRuntime>,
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
            detached_review_runtime: thread_service.clone(),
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
            external_thread_runtime: thread_service.clone(),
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

    pub(crate) async fn turn_start(
        &self,
        request_id: ConnectionRequestId,
        params: TurnStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        turn_path: &mut &'static str,
        observation: &mut TurnStartObservation,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        let mut phases = TurnStartPhases::start();
        let result = self
            .turn_start_inner(
                request_id,
                params,
                app_server_client_name,
                app_server_client_version,
                turn_path,
                observation,
                &mut phases,
            )
            .await;
        finish_turn_start(phases, *turn_path, result).map(|response| Some(response.into()))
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

    pub(crate) async fn turn_steer(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnSteerParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.turn_steer_inner(request_id, params)
            .await
            .map(|response| Some(response.into()))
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

    pub(crate) async fn thread_realtime_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_start_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_append_audio(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendAudioParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_append_audio_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_append_text(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendTextParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_append_text_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_stop(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStopParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.thread_realtime_stop_inner(request_id, params)
            .await
            .map(|response| response.map(Into::into))
    }

    pub(crate) async fn thread_realtime_list_voices(
        &self,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        Ok(Some(
            ThreadRealtimeListVoicesResponse {
                voices: RealtimeVoicesList::builtin(),
            }
            .into(),
        ))
    }

    pub(crate) async fn review_start(
        &self,
        request_id: &ConnectionRequestId,
        params: ReviewStartParams,
    ) -> Result<Option<ClientResponsePayload>, JSONRPCErrorError> {
        self.review_start_inner(request_id, params)
            .await
            .map(|()| None)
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

    fn review_request_from_target(
        target: ApiReviewTarget,
    ) -> Result<(ReviewRequest, String), JSONRPCErrorError> {
        let cleaned_target = match target {
            ApiReviewTarget::UncommittedChanges => ApiReviewTarget::UncommittedChanges,
            ApiReviewTarget::BaseBranch { branch } => {
                let branch = branch.trim().to_string();
                if branch.is_empty() {
                    return Err(invalid_request("branch must not be empty".to_string()));
                }
                ApiReviewTarget::BaseBranch { branch }
            }
            ApiReviewTarget::Commit { sha, title } => {
                let sha = sha.trim().to_string();
                if sha.is_empty() {
                    return Err(invalid_request("sha must not be empty".to_string()));
                }
                let title = title
                    .map(|t| t.trim().to_string())
                    .filter(|t| !t.is_empty());
                ApiReviewTarget::Commit { sha, title }
            }
            ApiReviewTarget::Custom { instructions } => {
                let trimmed = instructions.trim().to_string();
                if trimmed.is_empty() {
                    return Err(invalid_request(
                        "instructions must not be empty".to_string(),
                    ));
                }
                ApiReviewTarget::Custom {
                    instructions: trimmed,
                }
            }
        };

        let core_target = match cleaned_target {
            ApiReviewTarget::UncommittedChanges => CoreReviewTarget::UncommittedChanges,
            ApiReviewTarget::BaseBranch { branch } => CoreReviewTarget::BaseBranch { branch },
            ApiReviewTarget::Commit { sha, title } => CoreReviewTarget::Commit { sha, title },
            ApiReviewTarget::Custom { instructions } => CoreReviewTarget::Custom { instructions },
        };

        let hint = thread_service::review_prompts::user_facing_hint(&core_target);
        let review_request = ReviewRequest {
            target: core_target,
            user_facing_hint: Some(hint.clone()),
        };

        Ok((review_request, hint))
    }

    async fn request_trace_context(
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

    fn validate_external_root_turn_start_params(
        params: &TurnStartParams,
    ) -> Result<(), JSONRPCErrorError> {
        let mut unsupported_params = Vec::new();
        if params.responsesapi_client_metadata.is_some() {
            unsupported_params.push("responsesapiClientMetadata");
        }
        if params.environments.is_some() {
            unsupported_params.push("environments");
        }
        if params.cwd.is_some() {
            unsupported_params.push("cwd");
        }
        if params.runtime_workspace_roots.is_some() {
            unsupported_params.push("runtimeWorkspaceRoots");
        }
        if params.approval_policy.is_some() {
            unsupported_params.push("approvalPolicy");
        }
        if params.approvals_reviewer.is_some() {
            unsupported_params.push("approvalsReviewer");
        }
        if params.sandbox_policy.is_some() {
            unsupported_params.push("sandboxPolicy");
        }
        if params.permissions.is_some() {
            unsupported_params.push("permissions");
        }
        if params.service_tier.is_some() {
            unsupported_params.push("serviceTier");
        }
        if params.summary.is_some() {
            unsupported_params.push("summary");
        }
        if params.personality.is_some() {
            unsupported_params.push("personality");
        }
        if params.output_schema.is_some() {
            unsupported_params.push("outputSchema");
        }
        if params.collaboration_mode.is_some() {
            unsupported_params.push("collaborationMode");
        }

        if unsupported_params.is_empty() {
            Ok(())
        } else {
            Err(invalid_request(format!(
                "external root turn/start does not support {}",
                unsupported_params.join(", ")
            )))
        }
    }

    fn external_root_turn_start_message(
        input: &[V2UserInput],
    ) -> Result<String, JSONRPCErrorError> {
        if input.is_empty() {
            return Err(invalid_request(
                "external root turn/start input must include text",
            ));
        }

        let mut actual_chars = 0usize;
        let mut has_non_empty_text = false;
        let mut text_part_count = 0usize;
        let mut message = String::new();
        for item in input {
            match item {
                V2UserInput::Text {
                    text,
                    text_elements,
                } => {
                    if !text_elements.is_empty() {
                        return Err(invalid_request(
                            "external root turn/start only supports plain text input; text elements are not supported",
                        ));
                    }
                    if text_part_count > 0 {
                        actual_chars += 1;
                    }
                    text_part_count += 1;
                    actual_chars += text.chars().count();
                    if actual_chars > MAX_USER_INPUT_TEXT_CHARS {
                        return Err(Self::input_too_large_error(actual_chars));
                    }
                    if text_part_count > 1 {
                        message.push('\n');
                    }
                    message.push_str(text);
                    if !text.is_empty() {
                        has_non_empty_text = true;
                    }
                }
                V2UserInput::Image { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; image input is not supported",
                    ));
                }
                V2UserInput::LocalImage { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; local image input is not supported",
                    ));
                }
                V2UserInput::Skill { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; skill input is not supported",
                    ));
                }
                V2UserInput::Mention { .. } => {
                    return Err(invalid_request(
                        "external root turn/start only supports text input; mention input is not supported",
                    ));
                }
                V2UserInput::ConversationAnnotation { .. } => {
                    let text = item
                        .structured_annotation_prompt_text()
                        .expect("matched ConversationAnnotation");
                    if text_part_count > 0 {
                        actual_chars += 1;
                    }
                    text_part_count += 1;
                    actual_chars += text.chars().count();
                    if actual_chars > MAX_USER_INPUT_TEXT_CHARS {
                        return Err(Self::input_too_large_error(actual_chars));
                    }
                    if text_part_count > 1 {
                        message.push('\n');
                    }
                    message.push_str(&text);
                    has_non_empty_text = true;
                }
            }
        }

        if !has_non_empty_text {
            return Err(invalid_request(
                "external root turn/start input text must not be empty",
            ));
        }
        Ok(message)
    }

    fn build_in_progress_turn(turn_id: String) -> Turn {
        Turn {
            id: turn_id,
            items: vec![],
            items_view: TurnItemsView::NotLoaded,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    async fn external_root_turn_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        thread_id: ThreadId,
        params: TurnStartParams,
        // Some means both the external params and provider message were validated before load.
        prevalidated_message: Option<String>,
        observation: &mut TurnStartObservation,
    ) -> Result<TurnStartResponse, JSONRPCErrorError> {
        let message = match prevalidated_message {
            Some(message) => message,
            None => {
                if let Err(error) = Self::validate_external_root_turn_start_params(&params) {
                    self.track_error_response(request_id, &error, /*error_type*/ None);
                    return Err(error);
                }
                match Self::external_root_turn_start_message(&params.input) {
                    Ok(message) => message,
                    Err(error) => {
                        self.track_error_response(request_id, &error, /*error_type*/ None);
                        return Err(error);
                    }
                }
            }
        };
        let turn_id =
            self.external_thread_runtime
                .submit_external_input(
                    thread_id,
                    thread_service_api::ExternalThreadInput {
                        message,
                        user_inputs: params
                            .input
                            .into_iter()
                            .map(V2UserInput::into_core)
                            .collect(),
                    },
                )
                .await
                .map_err(|err| {
                    let error = match err {
                        CodexErr::ThreadNotFound(thread_id) => {
                            invalid_request(format!("thread not found: {thread_id}"))
                        }
                        CodexErr::InvalidRequest(message)
                        | CodexErr::UnsupportedOperation(message) => invalid_request(message),
                        err => internal_error(format!("failed to start external root turn: {err}")),
                    };
                    self.track_error_response(request_id, &error, /*error_type*/ None);
                    error
                })?;
        observation.turn_id = Some(turn_id.clone());
        self.outgoing
            .record_request_turn_id(request_id, &turn_id)
            .await;
        Ok(TurnStartResponse {
            turn: Self::build_in_progress_turn(turn_id),
        })
    }

    async fn reject_external_root_native_only_op(
        &self,
        request_id: Option<&ConnectionRequestId>,
        thread_id: ThreadId,
        method: &'static str,
    ) -> Result<(), JSONRPCErrorError> {
        let route = self
            .external_thread_runtime
            .external_thread_input_route(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect thread provider: {err}")))?;
        let provider = match route {
            ExternalThreadInputRoute::LiveExternal { provider, .. } => {
                Some(provider.provider_id().to_string())
            }
            ExternalThreadInputRoute::PersistedExternal { provider_id, .. } => Some(provider_id),
            ExternalThreadInputRoute::NativeRequired => None,
        };
        if let Some(provider) = provider {
            let error = unsupported_external_root_active_op(method, provider.as_str());
            if let Some(request_id) = request_id {
                self.track_error_response(request_id, &error, /*error_type*/ None);
            }
            return Err(error);
        }
        Ok(())
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the startup-resume guard is held across the turn-start sequence so a turn cannot start while the thread is still resuming; releasing it before the awaits would let a concurrent start observe a half-resumed thread"
    )]
    async fn turn_start_inner(
        &self,
        request_id: ConnectionRequestId,
        params: TurnStartParams,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        turn_path: &mut &'static str,
        observation: &mut TurnStartObservation,
        phases: &mut TurnStartPhases,
    ) -> Result<TurnStartResponse, JSONRPCErrorError> {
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
        let input_route = self
            .external_thread_runtime
            .external_thread_input_route(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect thread provider: {err}")))
            .inspect_err(|error| {
                self.track_error_response(&request_id, error, /*error_type*/ None);
            })?;
        mark(&mut phases.lap, &mut phases.route);
        match input_route {
            ExternalThreadInputRoute::LiveExternal { .. } => {
                *turn_path = "live_external";
                return self
                    .external_root_turn_start_inner(
                        &request_id,
                        thread_id,
                        params,
                        /*prevalidated_message*/ None,
                        observation,
                    )
                    .await;
            }
            ExternalThreadInputRoute::PersistedExternal { provider_id, .. } => {
                let prevalidated_message =
                    match Self::validate_external_root_turn_start_params(&params)
                        .and_then(|_| Self::external_root_turn_start_message(&params.input))
                    {
                        Ok(message) => message,
                        Err(error) => {
                            self.track_error_response(
                                &request_id,
                                &error,
                                /*error_type*/ None,
                            );
                            return Err(error);
                        }
                    };
                self.ensure_persisted_external_thread_loaded(thread_id, provider_id.as_str())
                    .await
                    .inspect_err(|error| {
                        self.track_error_response(&request_id, error, /*error_type*/ None);
                    })?;
                *turn_path = "persisted_external";
                return self
                    .external_root_turn_start_inner(
                        &request_id,
                        thread_id,
                        params,
                        Some(prevalidated_message),
                        observation,
                    )
                    .await;
            }
            ExternalThreadInputRoute::NativeRequired => {}
        }

        let resume_lock = self.thread_state_manager.startup_resume_lock(thread_id).await;
        let (mut resume_guard, waited) = match resume_lock.try_lock() {
            Ok(guard) => (guard, false),
            Err(_) => (
                tokio::time::timeout(std::time::Duration::from_secs(10), resume_lock.lock())
                    .await
                    .map_err(|_| invalid_request("timed out waiting for thread resume"))?,
                true,
            ),
        };
        if waited {
            let thread_state = self.thread_state_manager.thread_state(thread_id).await;
            if *resume_guard
                || thread_state
                    .lock()
                    .await
                    .active_in_progress_turn_snapshot()
                    .is_some_and(|turn| turn.started_at.is_some())
            {
                return Err(invalid_request("a turn started while waiting for thread resume"));
            }
        }
        mark(&mut phases.lap, &mut phases.resume_lock);
        if !waited || !self.live_thread_inspection.is_live_thread_loaded(thread_id).await {
            *turn_path = self.ensure_persisted_native_thread_loaded(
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
            if self.pending_thread_unloads.lock().await.contains(&thread_id) {
                return Err(invalid_request(format!("thread {thread_id} is closing; retry after the thread is closed")));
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
                        CodexErr::ThreadNotFound(thread_id) => {
                            invalid_request(format!("thread not found: {thread_id}"))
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
                    CodexThreadTurnContextOverrides {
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
                        effort,
                        summary,
                        service_tier: service_tier.clone(),
                        collaboration_mode: collaboration_mode.clone(),
                        personality,
                    },
                )
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    CodexErr::InvalidRequest(message) => invalid_request(message),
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
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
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
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    err => internal_error(format!("failed to load thread snapshot: {err}")),
                })?
                .config_snapshot;
            let thread_config = self
                .memory_startup_config_runtime
                .live_thread_memory_startup_config(thread_id)
                .await
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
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
        Ok(TurnStartResponse {
            turn: Self::build_in_progress_turn(turn_id),
        })
    }

    async fn ensure_persisted_native_thread_loaded(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        phases: &mut TurnStartPhases,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
    ) -> Result<&'static str, JSONRPCErrorError> {
        phases.resume.begin(phases.enabled);
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(invalid_request(format!(
                "thread {thread_id} is closing; retry after the thread is closed"
            )));
        }
        let live_before = self.live_thread_listener.live_thread_listener_handle(thread_id).await.ok().flatten();
        mark(&mut phases.resume.lap, &mut phases.resume.live_handle);
        let projected = if live_before.is_some() {
            self.thread_store
                .read_loaded_resume_thread(
                    thread_id,
                    /*include_latest_run_config*/ false,
                )
                .await
        } else {
            None
        };
        mark(&mut phases.resume.lap, &mut phases.resume.projected_read);
        if let (Some(stored_thread), Some(owner)) = (projected, live_before) {
            let repaired = self
                .repair_or_resume_native_thread(
                    thread_id,
                    parent_trace.clone(),
                    stored_thread,
                    Some(owner.clone()),
                    phases,
                    startup_prewarm_policy,
                )
                .await;
            mark(&mut phases.resume.lap, &mut phases.resume.projected_repair);
            match repaired {
                Ok(true) => return Ok("loaded_projected"),
                Ok(false) => {}
                Err(error) => {
                    if self.live_thread_listener.live_thread_listener_handle(thread_id).await
                        .ok().flatten().is_some_and(|current| Arc::ptr_eq(&owner, &current))
                    {
                        return Err(error);
                    }
                }
            }
        }
        let stored_thread = self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .map_err(thread_store_resume_read_error)?;
        mark(&mut phases.resume.lap, &mut phases.resume.full_read);
        let repaired_loaded = self
            .repair_or_resume_native_thread(
                thread_id,
                parent_trace,
                stored_thread,
                None,
                phases,
                startup_prewarm_policy,
            )
            .await?;
        mark(&mut phases.resume.lap, &mut phases.resume.full_repair);
        Ok(if repaired_loaded { "loaded_full" } else { "cold_full" })
    }

    async fn repair_or_resume_native_thread(
        &self,
        thread_id: ThreadId,
        parent_trace: Option<W3cTraceContext>,
        mut stored_thread: thread_store_api::StoredThread,
        expected_owner: Option<Arc<dyn thread_service_api::LiveThreadListenerHandle>>,
        phases: &mut TurnStartPhases,
        startup_prewarm_policy: thread_service::StartupPrewarmPolicy,
    ) -> Result<bool, JSONRPCErrorError> {
        let projected = expected_owner.is_some();
        if self.pending_thread_unloads.lock().await.contains(&thread_id) {
            return Err(invalid_request(format!("thread {thread_id} is closing; retry after the thread is closed")));
        }
        if let Some(expected) = expected_owner.as_ref()
            && !self.live_thread_listener.live_thread_listener_handle(thread_id).await
                .ok().flatten().is_some_and(|current| Arc::ptr_eq(expected, &current))
        {
            return Ok(false);
        }
        if stored_thread.archived_at.is_some() {
            return Err(invalid_request(format!("thread {thread_id} is archived")));
        }
        let mut persisted_metadata = match self.state_db.as_ref() {
            Some(state_db) => state_db.get_thread(thread_id).await.ok().flatten(),
            None => None,
        };
        mark(&mut phases.resume.lap, &mut phases.resume.state_db);
        let repair_cwd = persisted_metadata
            .as_ref()
            .map(|metadata| metadata.cwd.as_path())
            .unwrap_or(stored_thread.cwd.as_path());
        let stored_cwd = AbsolutePathBuf::relative_to_current_dir(
            path_utils::normalize_for_native_workdir(repair_cwd),
        )
        .map_err(|err| {
            internal_error(format!(
                "failed to normalize persisted cwd for thread {thread_id}: {err}"
            ))
        })?;
        let thread_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: stored_thread
                .history
                .take()
                .map(|history| history.items)
                .ok_or_else(|| {
                    internal_error(format!(
                        "thread {thread_id} did not include persisted history"
                    ))
                })?,
            rollout_path: stored_thread.rollout_path.clone(),
        });
        let session_source = stored_thread_session_source_with_agent_metadata(&stored_thread);
        let agent_metadata = stored_thread_root_agent_metadata_with_persisted(
            &stored_thread,
            persisted_metadata.as_ref(),
        )?;
        let resume_agent_role =
            native_agent_role_for_resume(Some(&session_source), agent_metadata.as_ref());
        let stored_agent_path = stored_thread.agent_path.clone();
        let stored_agent_role = stored_thread.agent_role.clone();
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        let mut persisted_model_provider_override = false;
        if let Some(persisted_metadata) = persisted_metadata.as_mut() {
            // A projected resume only has the head-only snapshot, which drops
            // `turn_context` and therefore cannot tell whether the stored run
            // config was superseded by later turns. Only the live thread's own
            // config snapshot is authoritative for this path. Cold restores
            // keep full history and reconcile from it.
            let reconciled = if projected {
                let live_config = self
                    .live_thread_inspection
                    .live_thread_config_snapshot(thread_id)
                    .await;
                mark(&mut phases.resume.lap, &mut phases.resume.live_config);
                // The thread unloaded after the owner check. Do not trust the
                // stale projection; let the caller fall back to the full read.
                let Some(live_config) = projected_resume_live_config(live_config, thread_id)?
                else {
                    return Ok(false);
                };
                merge_persisted_resume_metadata_from_live_config(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &live_config,
                )
            } else {
                merge_persisted_resume_metadata_from_history(
                    &mut request_overrides,
                    &mut typesafe_overrides,
                    persisted_metadata,
                    &thread_history,
                )
            };
            mark(&mut phases.resume.lap, &mut phases.resume.merge);
            // Track whether the provider override came from persisted metadata
            // (droppable when it vanished) rather than the caller.
            persisted_model_provider_override = typesafe_overrides.model_provider.is_some();
            let persisted = if reconciled {
                persist_reconciled_thread_run_config(&self.thread_store, persisted_metadata).await
            } else {
                Ok(())
            };
            mark(&mut phases.resume.lap, &mut phases.resume.persist);
            persisted?;
        }

        let live_snapshot = if self.live_thread_inspection.is_live_thread_loaded(thread_id).await {
            match self.live_thread_inspection.live_thread_config_refresh_snapshot(thread_id).await {
                Ok(snapshot) => Some(snapshot),
                Err(CodexErr::ThreadNotFound(_)) if projected => return Ok(false),
                Err(err) => return Err(internal_error(format!("failed to read live config for thread {thread_id}: {err}"))),
            }
        } else {
            None
        };
        mark(&mut phases.resume.lap, &mut phases.resume.refresh_snapshot);
        let mut load_config_buckets = phases
            .enabled
            .then(crate::request_processors::thread_processor::ResumeConfigTimings::default);
        let config = load_resume_config_for_agent_role_with_live_layers_timed(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            Some(stored_thread.cwd.clone()),
            resume_agent_role,
            /*prefer_persisted_cwd*/ true,
            persisted_model_provider_override,
            live_snapshot
                .as_ref()
                .map(|snapshot| snapshot.session_layers.as_slice()),
            load_config_buckets.as_mut(),
        )
        .await?;
        phases.resume.load_config_buckets = load_config_buckets;
        mark(&mut phases.resume.lap, &mut phases.resume.load_config);
        if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await
        {
            let repaired = self.live_thread_turn
                .apply_live_thread_persisted_resume_metadata(
                    thread_id,
                    expected_owner,
                    Arc::new(config),
                    stored_cwd,
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_path.clone())
                        .or_else(|| stored_thread.agent_path.clone()),
                    persisted_metadata
                        .as_ref()
                        .and_then(|metadata| metadata.agent_role.clone())
                        .or_else(|| stored_thread.agent_role.clone()),
                    // Turn admission consumes the hook runtime, so it must
                    // rebuild hooks and refresh plugin/skill caches here.
                    thread_service_api::LiveThreadHooksPolicy::Rebuild,
                )
                .await;
            mark(&mut phases.resume.lap, &mut phases.resume.apply_metadata);
            if projected && matches!(repaired, Err(CodexErr::ThreadNotFound(_))) {
                return Ok(false);
            }
            repaired
                .map_err(|err| match err {
                    CodexErr::ThreadNotFound(thread_id) => {
                        invalid_request(format!("thread not found: {thread_id}"))
                    }
                    CodexErr::InvalidRequest(message) => invalid_request(message),
                    err => internal_error(format!(
                        "failed to repair live thread resume metadata: {err}"
                    )),
                })?;
            return Ok(true);
        }
        if projected {
            return Ok(false);
        }
        // Separate lap so `resume_full_repair_ms` keeps covering the whole call;
        // these cold sub-laps are nested inside it, not carved out of it.
        // `phases.enabled` is false on a normal install, so no clock is read.
        let mut cold_lap = phases.enabled.then(std::time::Instant::now);
        let display_input = match &thread_history {
            InitialHistory::Resumed(history) => compact_native_turn_resume_display_input(&history.history),
            _ => unreachable!("native turn restore always uses resumed history"),
        };
        mark(&mut cold_lap, &mut phases.resume.cold_display_input);
        // The thread service fills these sub-laps through the existing
        // `RestoreTimings` sink; `None` unless the performance-timings gate is on, so
        // no clock is read inside the restore on a normal install.
        let mut restore_timings = phases
            .enabled
            .then(thread_service_api::RestoreTimings::default);
        let new_thread = self
            .native_thread_creation
            .resume_thread_with_history_and_source_with_prewarm(
                config,
                thread_history,
                session_source,
                agent_metadata,
                persisted_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.root_thread_mode)
                    .or(stored_thread.root_thread_mode),
                parent_trace,
                startup_prewarm_policy,
                // Break the `cold_resume_thread` lap into the same
                // `RestoreTimings` sub-buckets the `thread/read` path collects.
                restore_timings.as_mut(),
            )
            .await
            .map_err(|err| thread_materialization_error("resuming", err))?;
        mark(&mut cold_lap, &mut phases.resume.cold_resume_thread);
        if let Some(restore_timings) = restore_timings.as_ref() {
            phases.resume.cold_restore_preamble = restore_timings.resume_preamble;
            phases.resume.cold_restore_probe = restore_timings.resume_probe;
            phases.resume.cold_restore_prepare = restore_timings.resume_prepare;
            phases.resume.cold_restore_agent_path = restore_timings.agent_path_materialization;
            phases.resume.cold_restore_spawn_thread = restore_timings.spawn_thread;
            phases.resume.cold_restore_spawn_thread_permit = restore_timings.spawn_thread_permit;
            phases.resume.cold_restore_spawn_thread_live = restore_timings.spawn_thread_live;
            phases.resume.cold_restore_spawn_thread_env = restore_timings.spawn_thread_env;
            phases.resume.cold_restore_spawn_thread_codex_spawn =
                restore_timings.spawn_thread_codex_spawn;
            phases.resume.cold_restore_spawn_thread_finalize =
                restore_timings.spawn_thread_finalize;
            phases.resume.cold_restore_spawn_thread_lifecycle =
                restore_timings.spawn_thread_lifecycle;
            phases.resume.cold_restore_spawn_id =
                restore_timings.spawn_id.map(|id| id.to_string());
            phases.resume.cold_restore_persist_metadata = restore_timings.persist_metadata;
        }
        let new_thread = thread_processor_new_thread(new_thread);
        let thread_id = new_thread.thread_id;
        let session_configured = new_thread.session_configured;
        let config_snapshot = self
            .live_thread_inspection
            .live_thread_config_snapshot(thread_id)
            .await
            .map_err(|err| {
                internal_error(format!("failed to read live thread config snapshot: {err}"))
            })?;
        mark(&mut cold_lap, &mut phases.resume.cold_config_snapshot);
        let loaded_thread = build_thread_from_snapshot(
            thread_id,
            session_configured.session_id.to_string(),
            &config_snapshot,
            session_configured.rollout_path,
        );
        mark(&mut cold_lap, &mut phases.resume.cold_build_thread);
        // The cache-usage replay, the owned display projection, and its apply
        // are all synchronous CPU over the whole history. Running them inline
        // on the async worker starves every concurrently spawned task, so move
        // the owned `loaded_thread` and `display_input` into the blocking pool
        // and get the mutated thread back. Nothing is cloned: both values are
        // moved in and the thread is moved back out.
        let projection = apply_owned_display_projection_blocking(
            loaded_thread,
            display_input,
            phases.enabled,
        )
        .await;
        let mut loaded_thread = projection.thread;
        // The three sub-laps were measured inside the blocking task, covering
        // their real work. Reset the lap so the following marks (stored agent
        // metadata / upsert) still measure only their own step.
        phases.resume.cold_cache_usage = projection.cache_usage;
        phases.resume.cold_prepare_display = projection.prepare_display;
        phases.resume.cold_apply_display = projection.apply_display;
        cold_lap = phases.enabled.then(std::time::Instant::now);
        apply_stored_agent_metadata_to_loaded_thread(
            &mut loaded_thread,
            stored_agent_path,
            stored_agent_role,
        );
        mark(&mut cold_lap, &mut phases.resume.cold_stored_agent_metadata);
        self.thread_watch_manager
            .upsert_thread_silently_with_lifecycle_status(
                loaded_thread,
                stored_thread.thread_status.clone(),
            )
            .await;
        mark(&mut cold_lap, &mut phases.resume.cold_upsert_thread);
        Ok(false)
    }

    async fn ensure_persisted_external_thread_loaded(
        &self,
        thread_id: ThreadId,
        provider_id: &str,
    ) -> Result<(), JSONRPCErrorError> {
        if self
            .pending_thread_unloads
            .lock()
            .await
            .contains(&thread_id)
        {
            return Err(invalid_request(format!(
                "thread {thread_id} is closing; retry after the thread is closed"
            )));
        }
        let provider = thread_service_api::ExternalRootThreadProvider::from_provider_id(
            provider_id,
        )
        .ok_or_else(|| {
            invalid_request(format!(
                "persisted external thread {thread_id} has unsupported provider '{provider_id}'"
            ))
        })?;
        let stored_thread = self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .map_err(thread_store_resume_read_error)?;
        if stored_thread.archived_at.is_some() {
            return Err(invalid_request(format!("thread {thread_id} is archived")));
        }
        let persisted_metadata = match self.state_db.as_ref() {
            Some(state_db) => state_db.get_thread(thread_id).await.ok().flatten(),
            None => None,
        };
        let thread_history = InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: stored_thread
                .history
                .as_ref()
                .map(|history| history.items.clone())
                .ok_or_else(|| {
                    internal_error(format!(
                        "thread {thread_id} did not include persisted history"
                    ))
                })?,
            rollout_path: stored_thread.rollout_path.clone(),
        });
        let mut request_overrides = None;
        let mut typesafe_overrides = ConfigOverrides::default();
        if let Some(persisted_metadata) = persisted_metadata.as_ref() {
            merge_persisted_resume_metadata(
                &mut request_overrides,
                &mut typesafe_overrides,
                persisted_metadata,
            );
        }
        // The external CLI provider is selected by the runtime request below,
        // not by the native model-provider registry used while loading config.
        typesafe_overrides.model_provider = None;
        let config = load_resume_config_for_agent_role(
            &self.config_manager,
            request_overrides,
            typesafe_overrides,
            &thread_history,
            persisted_metadata.as_ref(),
            Some(stored_thread.cwd.clone()),
            /*resume_agent_role*/ None,
            /*prefer_persisted_cwd*/ true,
            /*persisted_model_provider_override*/ false,
        )
        .await?;
        let mut startup_config = external_thread_startup_config(config);
        startup_config.model_provider_id = provider.provider_id().to_string();
        if let Some(model) = stored_thread.model {
            startup_config.model = model;
        }
        startup_config.reasoning_effort = stored_thread.reasoning_effort;

        self.external_thread_runtime
            .reactivate_external_thread(thread_service_api::ExternalThreadReactivateRequest {
                thread_id,
                startup_config,
                provider,
            })
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) | CodexErr::UnsupportedOperation(message) => {
                    invalid_request(message)
                }
                err => internal_error(format!(
                    "failed to reactivate persisted external thread {thread_id}: {err}"
                )),
            })?;
        Ok(())
    }

    async fn thread_client_recovery_record_response_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadClientRecoveryRecordParams,
    ) -> Result<ThreadClientRecoveryRecordResponse, JSONRPCErrorError> {
        for (name, value) in [
            ("recoveryId", params.recovery_id.as_str()),
            ("activationId", params.activation_id.as_str()),
            ("releaseId", params.release_id.as_str()),
            ("reason", params.reason.as_str()),
            ("occurredAt", params.occurred_at.as_str()),
        ] {
            if value.trim().is_empty() {
                return Err(invalid_request(format!("{name} must not be empty")));
            }
        }
        chrono::DateTime::parse_from_rfc3339(&params.occurred_at)
            .map_err(|err| invalid_request(format!("occurredAt must be RFC 3339: {err}")))?;
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        if self.thread_state_manager.host_lifecycle_connection().await
            != Some(request_id.connection_id)
        {
            return Err(invalid_request(
                "thread/clientRecovery/record requires the registered host lifecycle connection",
            ));
        }
        let live_snapshot = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect recovery thread: {err}")))?;
        let presentation_identity = self
            .live_thread_presentation
            .live_thread_presentation_identity(thread_id)
            .await
            .map_err(|err| internal_error(format!("failed to inspect recovery thread: {err}")))?;
        if presentation_identity.name.as_deref() != Some("/self")
            || presentation_identity.forked_from_id.is_some()
            || !matches!(
                live_snapshot.config_snapshot.session_source,
                protocol::protocol::SessionSource::VSCode
            )
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target must be the system /self root thread",
            ));
        }
        if !self
            .thread_state_manager
            .bind_system_self_thread(request_id.connection_id, thread_id)
            .await
        {
            return Err(invalid_request(
                "thread/clientRecovery/record target does not match the registered system /self thread",
            ));
        }
        self.reject_external_root_native_only_op(None, thread_id, "thread/clientRecovery/record")
            .await?;

        let recorded = self
            .live_thread_client_recovery
            .record_live_thread_client_recovery(
                thread_id,
                protocol::protocol::ClientRecoveryEvent {
                    recovery_id: params.recovery_id,
                    activation_id: params.activation_id,
                    release_id: params.release_id,
                    reason: params.reason,
                    occurred_at: params.occurred_at,
                    fallback_release_id: params.fallback_release_id,
                },
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                CodexErr::InvalidRequest(message) => invalid_request(message),
                err => internal_error(format!("failed to record client recovery: {err}")),
            })?;
        Ok(ThreadClientRecoveryRecordResponse { recorded })
    }

    async fn set_app_server_client_info(
        &self,
        thread_id: ThreadId,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
    ) -> Result<(), JSONRPCErrorError> {
        let mcp_elicitations_auto_deny = xcode_26_4_mcp_elicitations_auto_deny(
            app_server_client_name.as_deref(),
            app_server_client_version.as_deref(),
        );
        self.live_thread_command
            .set_live_thread_app_server_client_info(
                thread_id,
                AppServerClientInfo {
                    app_server_client_name,
                    app_server_client_version,
                    mcp_elicitations_auto_deny,
                },
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to set app server client info: {err}")),
            })
    }

    async fn turn_steer_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnSteerParams,
    ) -> Result<TurnSteerResponse, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(&params.thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))
            .inspect_err(|error| {
                self.track_error_response(request_id, error, /*error_type*/ None);
            })?;

        if params.expected_turn_id.is_empty() {
            return Err(invalid_request("expectedTurnId must not be empty"));
        }
        self.outgoing
            .record_request_turn_id(request_id, &params.expected_turn_id)
            .await;
        if let Err(error) = Self::validate_v2_input_limit(&params.input) {
            self.track_error_response(
                request_id,
                &error,
                Some(AnalyticsJsonRpcError::Input(InputError::TooLarge)),
            );
            return Err(error);
        }
        self.reject_external_root_native_only_op(Some(request_id), thread_id, "turn/steer")
            .await?;

        let mapped_items: Vec<CoreInputItem> = params
            .input
            .into_iter()
            .map(V2UserInput::into_core)
            .collect();

        let turn_id = self
            .native_thread_steer
            .steer_live_thread_input(
                thread_id,
                mapped_items,
                Some(params.expected_turn_id.clone()),
                params.responsesapi_client_metadata,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to steer turn: {err}")),
            })?
            .map_err(|err| {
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
                            protocol::protocol::NonSteerableTurnKind::Review => (
                                "cannot steer a review turn".to_string(),
                                TurnSteerRequestError::NonSteerableReview,
                            ),
                            protocol::protocol::NonSteerableTurnKind::Compact => (
                                "cannot steer a compact turn".to_string(),
                                TurnSteerRequestError::NonSteerableCompact,
                            ),
                        };
                        let error = TurnError {
                            message: message.clone(),
                            codex_error_info: Some(CodexErrorInfo::ActiveTurnNotSteerable {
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
            })?;
        Ok(TurnSteerResponse { turn_id })
    }

    async fn prepare_realtime_conversation_thread(
        &self,
        request_id: &ConnectionRequestId,
        thread_id: &str,
    ) -> Result<Option<ThreadId>, JSONRPCErrorError> {
        let thread_id = ThreadId::from_string(thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;

        match self
            .ensure_conversation_listener(thread_id, request_id.connection_id)
            .await
        {
            Ok(EnsureConversationListenerResult::Attached) => {}
            Ok(EnsureConversationListenerResult::ConnectionClosed) => {
                return Ok(None);
            }
            Err(error) => return Err(error),
        }

        let realtime_enabled = self
            .live_thread_inspection
            .live_thread_feature_enabled(thread_id, Feature::RealtimeConversation)
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to read thread feature state: {err}")),
            })?;
        if !realtime_enabled {
            return Err(invalid_request(format!(
                "thread {thread_id} does not support realtime conversation"
            )));
        }

        Ok(Some(thread_id))
    }

    async fn thread_realtime_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStartParams,
    ) -> Result<Option<ThreadRealtimeStartResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationStart(ConversationStartParams {
                    output_modality: params.output_modality,
                    prompt: params.prompt,
                    realtime_session_id: params.realtime_session_id,
                    transport: params.transport.map(|transport| match transport {
                        ThreadRealtimeStartTransport::Websocket => {
                            ConversationStartTransport::Websocket
                        }
                        ThreadRealtimeStartTransport::Webrtc { sdp } => {
                            ConversationStartTransport::Webrtc { sdp }
                        }
                    }),
                    voice: params.voice,
                }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to start realtime conversation: {err}"))
            })?;
        Ok(Some(ThreadRealtimeStartResponse::default()))
    }

    async fn thread_realtime_append_audio_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendAudioParams,
    ) -> Result<Option<ThreadRealtimeAppendAudioResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationAudio(ConversationAudioParams {
                    frame: params.audio.into(),
                }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to append realtime conversation audio: {err}"
                ))
            })?;
        Ok(Some(ThreadRealtimeAppendAudioResponse::default()))
    }

    async fn thread_realtime_append_text_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeAppendTextParams,
    ) -> Result<Option<ThreadRealtimeAppendTextResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationText(ConversationTextParams { text: params.text }),
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!(
                    "failed to append realtime conversation text: {err}"
                ))
            })?;
        Ok(Some(ThreadRealtimeAppendTextResponse::default()))
    }

    async fn thread_realtime_stop_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ThreadRealtimeStopParams,
    ) -> Result<Option<ThreadRealtimeStopResponse>, JSONRPCErrorError> {
        let Some(thread_id) = self
            .prepare_realtime_conversation_thread(request_id, &params.thread_id)
            .await?
        else {
            return Ok(None);
        };
        self.live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::RealtimeConversationClose,
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to stop realtime conversation: {err}"))
            })?;
        Ok(Some(ThreadRealtimeStopResponse::default()))
    }

    fn build_review_turn(turn_id: String, display_text: &str) -> Turn {
        let items = if display_text.is_empty() {
            Vec::new()
        } else {
            vec![ThreadItem::UserMessage {
                id: turn_id.clone(),
                content: vec![V2UserInput::Text {
                    text: display_text.to_string(),
                    // Review prompt display text is synthesized; no UI element ranges to preserve.
                    text_elements: Vec::new(),
                }],
                model_input_provenance: None,
            }]
        };

        Turn {
            id: turn_id,
            items,
            items_view: TurnItemsView::NotLoaded,
            error: None,
            status: TurnStatus::InProgress,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }
    }

    async fn emit_review_started(
        &self,
        request_id: &ConnectionRequestId,
        turn: Turn,
        review_thread_id: String,
    ) {
        let response = ReviewStartResponse {
            turn,
            review_thread_id,
        };
        self.outgoing
            .send_response(request_id.clone(), response)
            .await;
    }

    async fn start_inline_review(
        &self,
        request_id: &ConnectionRequestId,
        parent_thread_id: ThreadId,
        review_request: ReviewRequest,
        display_text: &str,
    ) -> std::result::Result<(), JSONRPCErrorError> {
        self.reject_external_root_native_only_op(
            Some(request_id),
            parent_thread_id,
            "review/start",
        )
        .await?;
        let turn_id = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                parent_thread_id,
                Op::Review { review_request },
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("failed to start review: {err}")),
            })?;
        let turn = Self::build_review_turn(turn_id, display_text);
        self.emit_review_started(request_id, turn, parent_thread_id.to_string())
            .await;
        Ok(())
    }

    async fn start_detached_review(
        &self,
        request_id: &ConnectionRequestId,
        parent_thread_id: ThreadId,
        review_request: ReviewRequest,
        display_text: &str,
    ) -> std::result::Result<(), JSONRPCErrorError> {
        self.reject_external_root_native_only_op(
            Some(request_id),
            parent_thread_id,
            "review/start",
        )
        .await?;
        let mut config = self.config.as_ref().clone();
        if let Some(review_model) = &config.review_model {
            config.model = Some(review_model.clone());
        }

        let thread_id = self
            .detached_review_runtime
            .fork_detached_review_thread(
                parent_thread_id,
                config,
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| match err {
                CodexErr::ThreadNotFound(thread_id) => {
                    invalid_request(format!("thread not found: {thread_id}"))
                }
                err => internal_error(format!("error creating detached review thread: {err}")),
            })?;

        log_listener_attach_result(
            self.ensure_conversation_listener(thread_id, request_id.connection_id)
                .await,
            thread_id,
            request_id.connection_id,
            "review thread",
        );

        let fallback_provider = self.config.model_provider_id.as_str();
        match self
            .detached_review_runtime
            .read_detached_review_thread(thread_id)
            .await
        {
            Ok(stored_thread) => {
                let (mut thread, _) =
                    thread_from_stored_thread(stored_thread, fallback_provider, &self.config.cwd);
                thread.session_id = self
                    .live_thread_inspection
                    .live_thread_info(thread_id)
                    .await
                    .map_err(|err| {
                        invalid_request(format!("failed to read review thread live info: {err}"))
                    })?
                    .session_id
                    .to_string();
                self.thread_watch_manager
                    .upsert_thread_silently(thread.clone())
                    .await;
                thread.lifecycle_status = resolve_thread_status(
                    self.thread_watch_manager
                        .loaded_status_for_thread(&thread.id)
                        .await,
                    /*has_in_progress_turn*/ false,
                );
                let notif = thread_started_notification(thread);
                self.outgoing
                    .send_server_notification(ServerNotification::ThreadStarted(notif))
                    .await;
            }
            Err(err) => {
                tracing::warn!("failed to load summary for review thread {thread_id}: {err}");
            }
        }

        let turn_id = self
            .live_thread_command
            .submit_live_thread_op_with_trace(
                thread_id,
                Op::Review { review_request },
                self.request_trace_context(request_id).await,
            )
            .await
            .map_err(|err| {
                internal_error(format!("failed to start detached review turn: {err}"))
            })?;

        let turn = Self::build_review_turn(turn_id, display_text);
        let review_thread_id = thread_id.to_string();
        self.emit_review_started(request_id, turn, review_thread_id)
            .await;

        Ok(())
    }

    async fn review_start_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: ReviewStartParams,
    ) -> Result<(), JSONRPCErrorError> {
        let ReviewStartParams {
            thread_id,
            target,
            delivery,
        } = params;

        let parent_thread_id = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        let (review_request, display_text) = Self::review_request_from_target(target)?;
        match delivery.unwrap_or(ApiReviewDelivery::Inline).to_core() {
            CoreReviewDelivery::Inline => {
                self.start_inline_review(
                    request_id,
                    parent_thread_id,
                    review_request,
                    &display_text,
                )
                .await?;
            }
            CoreReviewDelivery::Detached => {
                self.start_detached_review(
                    request_id,
                    parent_thread_id,
                    review_request,
                    &display_text,
                )
                .await?;
            }
        }
        Ok(())
    }

    async fn turn_interrupt_inner(
        &self,
        request_id: &ConnectionRequestId,
        params: TurnInterruptParams,
    ) -> Result<Option<TurnInterruptResponse>, JSONRPCErrorError> {
        let TurnInterruptParams { thread_id, turn_id } = params;
        let is_startup_interrupt = turn_id.is_empty();

        let thread_uuid = ThreadId::from_string(&thread_id)
            .map_err(|err| invalid_request(format!("invalid thread id: {err}")))?;
        self.reject_external_root_native_only_op(Some(request_id), thread_uuid, "turn/interrupt")
            .await?;

        // Record turn interrupts so we can reply when TurnAborted arrives. Startup
        // interrupts do not have a turn and are acknowledged after submission.
        if !is_startup_interrupt {
            let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
            let is_running = matches!(
                self.thread_lifecycle_runtime
                    .live_thread_agent_status(thread_uuid)
                    .await
                    .map_err(|err| match err {
                        CodexErr::ThreadNotFound(thread_id) => {
                            invalid_request(format!("thread not found: {thread_id}"))
                        }
                        err => internal_error(format!("failed to read thread status: {err}")),
                    })?,
                AgentStatus::Running
            );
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
                thread_state.pending_interrupts.push(request_id.clone());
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
            Err(CodexErr::ThreadNotFound(thread_id)) => {
                if !is_startup_interrupt {
                    let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
                    let mut thread_state = thread_state.lock().await;
                    thread_state
                        .pending_interrupts
                        .retain(|pending_request_id| pending_request_id != request_id);
                }
                Err(invalid_request(format!("thread not found: {thread_id}")))
            }
            Err(err) => {
                if !is_startup_interrupt {
                    let thread_state = self.thread_state_manager.thread_state(thread_uuid).await;
                    let mut thread_state = thread_state.lock().await;
                    thread_state
                        .pending_interrupts
                        .retain(|pending_request_id| pending_request_id != request_id);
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
            codex_home: self.config.codex_home.to_path_buf(),
            skills_watcher: Arc::clone(&self.skills_watcher),
            thread_idle_unload_delay: Duration::from_secs(self.config.thread_idle_unload_sec),
        }
    }

    async fn ensure_conversation_listener(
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
}

/// Classify a live config read taken for a projected resume.
///
/// `None` means the thread unloaded after the owner check, which must fall back
/// to the full read instead of trusting the stale projection.
fn projected_resume_live_config(
    result: Result<thread_service_api::ThreadConfigSnapshot, CodexErr>,
    thread_id: ThreadId,
) -> Result<Option<thread_service_api::ThreadConfigSnapshot>, JSONRPCErrorError> {
    match result {
        Ok(live_config) => Ok(Some(live_config)),
        Err(CodexErr::ThreadNotFound(_)) => Ok(None),
        Err(err) => Err(internal_error(format!(
            "failed to read live config for thread {thread_id}: {err}"
        ))),
    }
}

fn xcode_26_4_mcp_elicitations_auto_deny(
    client_name: Option<&str>,
    client_version: Option<&str>,
) -> bool {
    // Xcode 26.4 shipped before app-server MCP elicitation requests were
    // client-visible. Keep elicitations auto-denied for that client line.
    // TODO: Remove this compatibility hack once Xcode 26.4 ages out.
    client_name == Some("Xcode")
        && client_version.is_some_and(|version| version.starts_with("26.4"))
}

#[cfg(test)]
mod tests {
    use super::TurnRequestProcessor;
    use app_server_protocol::UserInput;
    use protocol::error::CodexErr;
    use protocol::user_input::ConversationAnnotationSelection;
    use protocol::user_input::ConversationAnnotationSource;

    /// The outer spawn-thread laps tile `cold_restore_spawn_thread`; a valid
    /// decomposition (sum at or below the parent) must pass.
    #[test]
    fn spawn_thread_decomposition_holds_within_parent() {
        let mut phases = super::TurnStartPhases::default();
        phases.resume.cold_restore_spawn_thread = Some(std::time::Duration::from_millis(400));
        phases.resume.cold_restore_spawn_thread_permit = Some(std::time::Duration::from_millis(2));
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

    fn text(value: &str) -> UserInput {
        UserInput::Text {
            text: value.to_string(),
            text_elements: Vec::new(),
        }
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
                self.0
                    .lock()
                    .unwrap()
                    .push(CapturedEvent {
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
        phases.resume.cold_restore_spawn_thread_permit = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_live = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_env = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_codex_spawn = Some(std::time::Duration::from_micros(3));
        phases.resume.cold_restore_spawn_thread_finalize = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_thread_lifecycle = Some(std::time::Duration::from_micros(1));
        phases.resume.cold_restore_spawn_id = Some("spawn-id-1".to_string());
        phases.resume.cold_restore_persist_metadata = Some(std::time::Duration::from_micros(4));
        super::mark(&mut cold_lap, &mut phases.resume.cold_apply_display);
        super::mark(&mut cold_lap, &mut phases.resume.cold_stored_agent_metadata);

        let (_, events) =
            capture_events(|| super::finish_turn_start::<()>(phases, "loaded_projected", Ok(())));
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].fields["event"], "turn_start_phases");
        assert_eq!(events[0].fields["rpc_method"], "turn/start");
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
            "resume_cold_restore_spawn_thread_permit_ms",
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

    #[test]
    fn projected_resume_declines_when_the_live_thread_unloaded() {
        let thread_id = protocol::ThreadId::new();

        let declined = super::projected_resume_live_config(
            Err(CodexErr::ThreadNotFound(thread_id)),
            thread_id,
        )
        .expect("an unloaded thread declines instead of failing");
        assert!(
            declined.is_none(),
            "the caller must fall back to the full read"
        );
    }

    #[test]
    fn projected_resume_reports_unexpected_live_config_errors() {
        let thread_id = protocol::ThreadId::new();

        let error = super::projected_resume_live_config(
            Err(CodexErr::Fatal("live config unavailable".to_string())),
            thread_id,
        )
        .expect_err("unexpected errors must surface");
        assert!(error.message.contains("failed to read live config"));
    }

    #[test]
    fn external_message_preserves_empty_text_part_separators() {
        assert_eq!(
            TurnRequestProcessor::external_root_turn_start_message(&[
                text("first"),
                text(""),
                text("third"),
            ])
            .expect("external message"),
            "first\n\nthird"
        );
    }

    #[test]
    fn external_browser_annotation_uses_canonical_provider_text() {
        let annotation = UserInput::ConversationAnnotation {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-1".to_string(),
            source: ConversationAnnotationSource::BrowserDom {
                annotation_session_id: "tab-1:4".to_string(),
                browser_tab_id: "tab-1".to_string(),
                page_url: "https://example.com/settings".to_string(),
                page_title: "Settings".to_string(),
            },
            comment: "Clarify this action.".to_string(),
            selections: vec![ConversationAnnotationSelection::BrowserDom {
                id: "tab-1:4:1".to_string(),
                summary: "Save changes".to_string(),
                selector_hint: "button#save".to_string(),
                role: Some("button".to_string()),
            }],
        };
        let expected = annotation
            .structured_annotation_prompt_text()
            .expect("browser annotation prompt text");

        assert_eq!(
            TurnRequestProcessor::external_root_turn_start_message(&[
                text("before"),
                annotation,
                text("after"),
            ])
            .expect("external message"),
            format!("before\n{expected}\nafter")
        );
    }
}
