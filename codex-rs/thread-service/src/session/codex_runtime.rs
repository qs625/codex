use super::*;
use file_system::LOCAL_FS;
use std::sync::atomic::{AtomicUsize, Ordering};

// Process-local so an admission remains observable across unload/reload.
// This is only a change detector for the opt-in recovery snapshot.
pub(crate) static NATIVE_ADMISSION_REVISION: AtomicUsize = AtomicUsize::new(0);

#[derive(Debug)]
pub(crate) struct QueuedSubmission {
    pub(crate) submission: Submission,
    pub(crate) admission: Option<SubmissionAdmission>,
}

#[derive(Debug)]
pub(crate) struct SubmissionAdmission(Arc<AtomicUsize>);

/// Opt-in timing for the catalog lookups a new session performs before it can
/// build a model client. Gated by the performance-timings marker, so a
/// normal install only reads the clock when tracing is explicitly enabled.
///
/// `resolve_default_model` resolves against the catalog internally, so its lap
/// includes a `list_models` pass of its own; it is not disjoint from
/// `list_models`.
#[derive(Clone, Copy)]
enum CatalogPhase {
    ListModels,
    ResolveDefaultModel,
}

struct CatalogTiming {
    enabled: bool,
    lap: Option<std::time::Instant>,
    list_models: Option<std::time::Duration>,
    resolve_default_model: Option<std::time::Duration>,
}

impl CatalogTiming {
    fn start() -> Self {
        let enabled = model_service::performance_timings_enabled();
        Self {
            enabled,
            lap: enabled.then(std::time::Instant::now),
            list_models: None,
            resolve_default_model: None,
        }
    }

    fn mark(&mut self, phase: CatalogPhase) {
        let Some(started) = self.lap else {
            return;
        };
        let elapsed = started.elapsed();
        self.lap = Some(std::time::Instant::now());
        match phase {
            CatalogPhase::ListModels => self.list_models = Some(elapsed),
            CatalogPhase::ResolveDefaultModel => self.resolve_default_model = Some(elapsed),
        }
    }

    fn emit(&self, provider_id: &str, refresh: ModelCatalogRefresh, ok: bool) {
        if !self.enabled {
            return;
        }
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        if ok {
            tracing::info!(
                target: "app_server.performance",
                event = "session_catalog_lookup", provider_id, ok,
                refresh = ?refresh,
                list_models_ms = ms(self.list_models),
                resolve_default_model_ms = ms(self.resolve_default_model),
                "session catalog lookup timing"
            );
        } else {
            tracing::warn!(
                target: "app_server.performance",
                event = "session_catalog_lookup", provider_id, ok,
                refresh = ?refresh,
                list_models_ms = ms(self.list_models),
                resolve_default_model_ms = ms(self.resolve_default_model),
                "session catalog lookup timing"
            );
        }
    }
}

pub(crate) struct SubmissionReceiver(pub(crate) Receiver<QueuedSubmission>);

/// Opt-in timing for the serial awaits a cold spawn performs before a session
/// exists. `resume_thread` spends most of its cold budget inside `Codex::spawn`,
/// so these laps explain where that time goes.
///
/// The named laps do not cover every await between spawn start and `Session::new`
/// returning: the catalog lookups emit their own `session_catalog_lookup` event,
/// and `get_model_info` / `get_dynamic_tools` are measured only through
/// `unaccounted_ms`. `total_ms` is the whole span, so `total_ms` minus the named
/// laps stays visible instead of silently going missing.
///
/// Gated by the same performance-timings marker as [`CatalogTiming`]: when tracing is
/// off, every field stays `None` and the clock is never read.
#[derive(Clone, Copy)]
enum SpawnPhase {
    /// Time to *dispatch* the background skill prewarm, not to run it.
    /// The real cold scan cost is reported by the skill service's
    /// `skills_for_config_phases` event (`total_ms` + `cache_hit`).
    SkillsPrewarmDispatch,
    UserInstructions,
    ExecPolicy,
    SessionNew,
}

/// Sub-laps of `Session::new`, filled in by the constructor and folded into the
/// existing `session_spawn_phases` event. Every field stays `None` when tracing
/// is off, so the clock is never read on a normal install.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct SessionInitTimings {
    /// The three concurrent legs of the `tokio::join!` in `Session::new`.
    pub(crate) thread_persistence: Option<std::time::Duration>,
    pub(crate) state_db: Option<std::time::Duration>,
    pub(crate) auth_mcp: Option<std::time::Duration>,
    /// Serial sub-laps inside `auth_and_mcp`; `None` unless tracing is on.
    pub(crate) auth_snapshot: Option<std::time::Duration>,
    pub(crate) effective_servers: Option<std::time::Duration>,
    pub(crate) compute_auth_statuses: Option<std::time::Duration>,
    /// Which `InitialHistory` arm this spawn took. Recorded so NEW and RESUME
    /// spawns can be separated in the log instead of inferred after the fact.
    pub(crate) initial_history_kind: Option<&'static str>,
    /// Inside `thread_persistence`: create vs resume. Mutually exclusive.
    pub(crate) live_thread_create: Option<std::time::Duration>,
    pub(crate) live_thread_resume: Option<std::time::Duration>,
    /// The serial tail after `tokio::join!` (everything before `Session::new`
    /// returns), including `record_initial_history`.
    pub(crate) serial_tail: Option<std::time::Duration>,
    /// Inside the serial tail: everything from the end of the join to just
    /// before `start_session_mcp_runtime` — building the session, hooks, model
    /// client, display history clone, and the `SessionConfigured` events.
    pub(crate) session_setup: Option<std::time::Duration>,
    /// Inside `session_setup`: the `model_service.create_client` await.
    pub(crate) setup_model_client: Option<std::time::Duration>,
    /// Inside `session_setup`: cloning the resumed rollout items into the
    /// display-history view. This is the part that scales with history length.
    pub(crate) setup_display_history: Option<std::time::Duration>,
    /// Inside `session_setup`: sending the initial `SessionConfigured` events.
    pub(crate) setup_events: Option<std::time::Duration>,
    /// Inside `session_setup`: `build_hooks_for_config` (constructs the hook
    /// runtime).
    pub(crate) setup_hooks: Option<std::time::Duration>,
    /// Inside `session_setup`: starting the managed network proxy, if any.
    pub(crate) setup_network_proxy: Option<std::time::Duration>,
    /// Inside `session_setup`: config-lock validate + export.
    pub(crate) setup_config_lock: Option<std::time::Duration>,
    /// Inside `session_setup`: resolving the live thread's local rollout path.
    pub(crate) setup_rollout_path: Option<std::time::Duration>,
    /// Inside `session_setup`: preparing the thread `role.md` (ensure it exists
    /// for exact-file sandbox grants, copy it for forks, and read it back).
    pub(crate) setup_role_file: Option<std::time::Duration>,
    /// Inside `session_setup`: building the rollout trace metadata plus the
    /// session telemetry and emitting the start-of-session metrics/logs.
    pub(crate) setup_telemetry: Option<std::time::Duration>,
    /// Inside `session_setup`: selecting the default shell and starting the
    /// shell-snapshot task.
    pub(crate) setup_shell: Option<std::time::Duration>,
    /// Inside `session_setup`: building `SessionState` and the session-scoped
    /// network approval plumbing. `setup_network_proxy` is nested inside this
    /// lap (not disjoint from it).
    pub(crate) setup_session_state: Option<std::time::Duration>,
    /// Inside `session_setup`: building `SessionServices` plus the session and
    /// thread extension stores and contributor hooks.
    pub(crate) setup_services: Option<std::time::Duration>,
    /// Inside `session_setup`: building the presentation snapshot (stored-head
    /// facts plus the rollout-derived live fields).
    pub(crate) setup_presentation: Option<std::time::Duration>,
    /// Inside `session_setup`: constructing the `Session` value itself,
    /// including the rollout-derived cache-usage state and the display mirror.
    pub(crate) setup_session_construct: Option<std::time::Duration>,
    /// Inside `session_setup`: awaiting the background stored-thread head read
    /// that supplies the thread title/presentation.
    pub(crate) setup_stored_head: Option<std::time::Duration>,
    /// Inside `setup_stored_head`: the delay between spawning the head-read task
    /// and the task body actually starting to run. A large value means the
    /// tokio worker was busy (scheduling starvation) rather than the read being
    /// slow; it is disjoint from `setup_stored_head_body`.
    pub(crate) setup_stored_head_queue: Option<std::time::Duration>,
    /// Inside `setup_stored_head`: the time the head-read task body took once it
    /// began.
    pub(crate) setup_stored_head_body: Option<std::time::Duration>,
    /// The gap between spawning the head-read task and starting to await it: the
    /// window the concurrent setup legs (hooks, model client, display history)
    /// run in. `queue + body - leg_gap` reconciles with `setup_stored_head`
    /// (floored at zero) because the await only pays what is left of the task.
    /// If `queue` is close to this value the read did not overlap the legs at
    /// all — it only began when awaited.
    ///
    /// This reconciliation is verified by release measurement (cold resumes:
    /// max error ~0.2ms); the unit tests only cover field emission, not timing.
    pub(crate) setup_stored_head_leg_gap: Option<std::time::Duration>,
    /// Inside the serial tail: the whole `start_session_mcp_runtime` call. This
    /// is shared by resume and new spawns and used to be the black box that
    /// `serial_tail_ms - record_initial_history_ms` only bounded.
    pub(crate) mcp_runtime: Option<std::time::Duration>,
    /// Inside the serial tail: the whole `record_initial_history` call.
    pub(crate) record_initial_history: Option<std::time::Duration>,
    /// Sub-laps of `record_initial_history`.
    pub(crate) new_default_turn: Option<std::time::Duration>,
    pub(crate) initial_context: Option<std::time::Duration>,
    /// The `build_initial_context_with_overrides` call inside
    /// `record_initial_context_and_set_reference_context_item`.
    pub(crate) initial_context_build: Option<std::time::Duration>,
    /// Sub-laps of `initial_context`, in call order. They tile the black box
    /// between `initial_context_build` and the end of
    /// `record_initial_context_and_set_reference_context_item`, so their sum
    /// plus `initial_context_build` must reconstruct `initial_context`. All
    /// `None` unless tracing is on, so a normal install reads no clock.
    pub(crate) initial_context_display_clone: Option<std::time::Duration>,
    pub(crate) initial_context_turn_item: Option<std::time::Duration>,
    pub(crate) initial_context_record_items: Option<std::time::Duration>,
    pub(crate) initial_context_persist: Option<std::time::Duration>,
    pub(crate) initial_context_deliver: Option<std::time::Duration>,
    pub(crate) initial_context_set_reference: Option<std::time::Duration>,
    pub(crate) ensure_materialized: Option<std::time::Duration>,
    pub(crate) flush_rollout: Option<std::time::Duration>,
    /// Sub-laps of `new_default_turn_ms`. On a resume spawn this is where the
    /// spawn cost actually lives, so these are the buckets that explain it.
    pub(crate) turn_resolve_environments: Option<std::time::Duration>,
    pub(crate) turn_sync_mcp_policy: Option<std::time::Duration>,
    pub(crate) turn_build_config: Option<std::time::Duration>,
    pub(crate) turn_model_info: Option<std::time::Duration>,
    pub(crate) turn_role_instructions: Option<std::time::Duration>,
    /// Covers the skill input build, the optional per-turn cache clear, and
    /// the `skills_for_config` await.
    pub(crate) turn_skills: Option<std::time::Duration>,
    /// Whole `make_turn_context`, plus its two notable serial awaits.
    pub(crate) turn_make_context: Option<std::time::Duration>,
    /// Inside `turn_make_context`; not disjoint from it.
    pub(crate) turn_prepare_provider: Option<std::time::Duration>,
    pub(crate) turn_tools_config: Option<std::time::Duration>,
}

/// The single decision point for whether `Session::new` may read clocks for its
/// sub-laps. `None` means "do not measure": every downstream site keys off the
/// sink being present, so the gate is decided here exactly once.
fn session_init_sink(trace_enabled: bool) -> Option<SessionInitTimings> {
    trace_enabled.then(SessionInitTimings::default)
}

struct SpawnPhases {
    enabled: bool,
    started: Option<std::time::Instant>,
    lap: Option<std::time::Instant>,
    total: Option<std::time::Duration>,
    /// Spawn cost of handing the skill load to a background task. It is near
    /// zero by construction; the actual cold scan happens off the critical
    /// path and is measured by `skills_for_config_phases`, not here.
    skills_prewarm_dispatch: Option<std::time::Duration>,
    user_instructions: Option<std::time::Duration>,
    exec_policy: Option<std::time::Duration>,
    session_new: Option<std::time::Duration>,
    session_init: SessionInitTimings,
    /// Shared with the outer restore event so the two can be correlated.
    spawn_id: Option<protocol::ThreadId>,
}

impl SpawnPhases {
    fn start() -> Self {
        let enabled = model_service::performance_timings_enabled();
        let started = enabled.then(std::time::Instant::now);
        Self {
            enabled,
            started,
            lap: started,
            total: None,
            skills_prewarm_dispatch: None,
            user_instructions: None,
            exec_policy: None,
            session_new: None,
            session_init: SessionInitTimings::default(),
            spawn_id: None,
        }
    }

    /// Fold the `Session::new` sub-laps into this event. `None` is a no-op so
    /// callers that could not measure (tests, tracing off) stay silent.
    fn record_session_init(&mut self, timings: Option<SessionInitTimings>) {
        if let Some(timings) = timings {
            self.session_init = timings;
        }
    }

    fn mark(&mut self, phase: SpawnPhase) {
        let Some(started) = self.lap else {
            return;
        };
        let elapsed = started.elapsed();
        self.lap = Some(std::time::Instant::now());
        match phase {
            SpawnPhase::SkillsPrewarmDispatch => self.skills_prewarm_dispatch = Some(elapsed),
            SpawnPhase::UserInstructions => self.user_instructions = Some(elapsed),
            SpawnPhase::ExecPolicy => self.exec_policy = Some(elapsed),
            SpawnPhase::SessionNew => {
                self.session_new = Some(elapsed);
                self.total = self.started.map(|started| started.elapsed());
            }
        }
    }

    /// Restart the lap without recording it, for work that is already measured
    /// elsewhere (the catalog lookups emit their own event) or that is not part
    /// of the spawn phases.
    fn restart_lap(&mut self) {
        if self.enabled {
            self.lap = Some(std::time::Instant::now());
        }
    }

    fn emit(
        &self,
        provider_id: &str,
        thread_id: Option<ThreadId>,
        ok: bool,
        trigger: crate::StartupPrewarmPolicy,
    ) {
        if !self.enabled {
            return;
        }
        // Why this spawn happened, in a field that survives in the log. A
        // `turn/start` cold restore passes `Schedule` because a turn runs next;
        // a `thread/read`-only restore passes `Defer`. The same thread can be
        // cold-restored more than once, so a bare `thread_id` cannot tell a
        // `turn/start` restore apart from a read-only one — this label is what
        // lets the turn-start phase event be paired with its spawn.
        let trigger = match trigger {
            crate::StartupPrewarmPolicy::Schedule => "turn",
            crate::StartupPrewarmPolicy::Defer => "read",
        };
        // Record the bare uuid (`Display`), not `Debug`: log_db keys rows by
        // `thread_id` for filtering and retention partitions. `None` records no
        // field at all, so a missing id never becomes an empty-string partition.
        let thread_id = thread_id.map(tracing::field::display);
        let spawn_id = self.spawn_id.map(tracing::field::display);
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        let unaccounted = self.total.map(|total| {
            // `session_init` laps are sub-laps of `session_new`, so they are
            // deliberately excluded here to avoid double-counting.
            let named = [
                self.skills_prewarm_dispatch,
                self.user_instructions,
                self.exec_policy,
                self.session_new,
            ]
            .into_iter()
            .flatten()
            .sum::<std::time::Duration>();
            total.saturating_sub(named)
        });
        // Single field set, level chosen by outcome: success is an INFO
        // diagnostic, failure stays WARN.
        macro_rules! emit_spawn_phases {
            ($level:expr) => {
                tracing::event!(
                    target: "app_server.performance",
                    $level,
                    event = "session_spawn_phases", provider_id, thread_id = thread_id.as_ref(), ok, trigger,
            spawn_id = spawn_id.as_ref(),
            total_ms = ms(self.total),
            unaccounted_ms = ms(unaccounted),
            skills_prewarm_dispatch_ms = ms(self.skills_prewarm_dispatch),
            user_instructions_ms = ms(self.user_instructions),
            exec_policy_ms = ms(self.exec_policy),
            session_new_ms = ms(self.session_new),
            // Sub-laps of `session_new_ms`, not disjoint from it.
            thread_persistence_ms = ms(self.session_init.thread_persistence),
            state_db_ms = ms(self.session_init.state_db),
            auth_mcp_ms = ms(self.session_init.auth_mcp),
            auth_snapshot_ms = ms(self.session_init.auth_snapshot),
            effective_servers_ms = ms(self.session_init.effective_servers),
            compute_auth_statuses_ms = ms(self.session_init.compute_auth_statuses),
            // Lets NEW and RESUME spawns be separated without post-hoc joins.
            initial_history_kind = self.session_init.initial_history_kind,
            // Sub-laps of `thread_persistence_ms` (mutually exclusive).
            live_thread_create_ms = ms(self.session_init.live_thread_create),
            live_thread_resume_ms = ms(self.session_init.live_thread_resume),
            // Serial tail after the join, and its own sub-laps.
            serial_tail_ms = ms(self.session_init.serial_tail),
            session_setup_ms = ms(self.session_init.session_setup),
            setup_model_client_ms = ms(self.session_init.setup_model_client),
            setup_display_history_ms = ms(self.session_init.setup_display_history),
            setup_events_ms = ms(self.session_init.setup_events),
            setup_hooks_ms = ms(self.session_init.setup_hooks),
            setup_network_proxy_ms = ms(self.session_init.setup_network_proxy),
            setup_config_lock_ms = ms(self.session_init.setup_config_lock),
            // Sub-laps of `session_setup_ms` that used to be unaccounted.
            setup_rollout_path_ms = ms(self.session_init.setup_rollout_path),
            setup_role_file_ms = ms(self.session_init.setup_role_file),
            setup_telemetry_ms = ms(self.session_init.setup_telemetry),
            setup_shell_ms = ms(self.session_init.setup_shell),
            setup_session_state_ms = ms(self.session_init.setup_session_state),
            setup_services_ms = ms(self.session_init.setup_services),
            setup_presentation_ms = ms(self.session_init.setup_presentation),
            setup_session_construct_ms = ms(self.session_init.setup_session_construct),
            setup_stored_head_ms = ms(self.session_init.setup_stored_head),
            setup_stored_head_queue_ms = ms(self.session_init.setup_stored_head_queue),
            setup_stored_head_body_ms = ms(self.session_init.setup_stored_head_body),
            setup_stored_head_leg_gap_ms = ms(self.session_init.setup_stored_head_leg_gap),
            mcp_runtime_ms = ms(self.session_init.mcp_runtime),
            record_initial_history_ms = ms(self.session_init.record_initial_history),
            new_default_turn_ms = ms(self.session_init.new_default_turn),
            initial_context_ms = ms(self.session_init.initial_context),
            initial_context_build_ms = ms(self.session_init.initial_context_build),
            // Sub-laps of `initial_context_ms` (after the build); they tile the
            // rest of the call in order.
            initial_context_display_clone_ms = ms(self.session_init.initial_context_display_clone),
            initial_context_turn_item_ms = ms(self.session_init.initial_context_turn_item),
            initial_context_record_items_ms = ms(self.session_init.initial_context_record_items),
            initial_context_persist_ms = ms(self.session_init.initial_context_persist),
            initial_context_deliver_ms = ms(self.session_init.initial_context_deliver),
            initial_context_set_reference_ms = ms(self.session_init.initial_context_set_reference),
            ensure_materialized_ms = ms(self.session_init.ensure_materialized),
            flush_rollout_ms = ms(self.session_init.flush_rollout),
            // Sub-laps of `new_default_turn_ms`, in call order. Not disjoint
            // from it and not all disjoint from each other (make_turn_context
            // wraps prepare_provider and tools_config).
            turn_resolve_environments_ms = ms(self.session_init.turn_resolve_environments),
            turn_sync_mcp_policy_ms = ms(self.session_init.turn_sync_mcp_policy),
            turn_build_config_ms = ms(self.session_init.turn_build_config),
            turn_model_info_ms = ms(self.session_init.turn_model_info),
            turn_role_instructions_ms = ms(self.session_init.turn_role_instructions),
            turn_skills_ms = ms(self.session_init.turn_skills),
            turn_make_context_ms = ms(self.session_init.turn_make_context),
            turn_prepare_provider_ms = ms(self.session_init.turn_prepare_provider),
            turn_tools_config_ms = ms(self.session_init.turn_tools_config),
            "session spawn phase timing"
        );
            };
        }
        if ok {
            emit_spawn_phases!(tracing::Level::INFO);
        } else {
            emit_spawn_phases!(tracing::Level::WARN);
        }
    }
}

/// Enqueue one submission with a bounded wait. `async_channel::Sender::send` is
/// cancel-safe: dropping the future on timeout does not enqueue the submission.
pub(crate) async fn send_submission_bounded(
    tx: &Sender<QueuedSubmission>,
    queued: QueuedSubmission,
    op_kind: &'static str,
    timeout: Duration,
) -> ProtocolResult<()> {
    let started = std::time::Instant::now();
    match tokio::time::timeout(timeout, tx.send(queued)).await {
        Ok(Ok(())) => {
            let waited = started.elapsed();
            if waited >= SUBMISSION_SEND_SLOW_WARN {
                tracing::warn!(
                    target: "app_server.performance",
                    event = "submission_send_slow",
                    op = op_kind,
                    wait_ms = waited.as_secs_f64() * 1000.0,
                    "waited for the session submission queue"
                );
            }
            Ok(())
        }
        Ok(Err(_)) => Err(ProtocolErr::InternalAgentDied),
        Err(_) => {
            tracing::warn!(
                target: "app_server.performance",
                event = "submission_send_timeout",
                op = op_kind,
                timeout_ms = timeout.as_secs_f64() * 1000.0,
                "timed out waiting for the session submission queue"
            );
            Err(ProtocolErr::InvalidRequest(format!(
                "timed out after {timeout:?} waiting for the session submission queue ({op_kind}); the session loop is busy and the op was not enqueued"
            )))
        }
    }
}

impl Drop for SubmissionReceiver {
    fn drop(&mut self) {
        self.0.close();
        while self.0.try_recv().is_ok() {}
    }
}

impl Drop for SubmissionAdmission {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl QueuedSubmission {
    pub(crate) fn new(submission: Submission, session: &Session) -> Self {
        let admission = matches!(
            &submission.op,
            Op::UserInput { .. } | Op::UserInputWithTurnContext { .. } | Op::UserTurn { .. }
        )
        .then(|| {
            let count = Arc::clone(&session.native_submissions_in_handoff);
            count.fetch_add(1, Ordering::AcqRel);
            NATIVE_ADMISSION_REVISION.fetch_add(1, Ordering::AcqRel);
            SubmissionAdmission(count)
        });
        Self { submission, admission }
    }
}

/// The high-level interface to the Codex system.
/// It operates as a queue pair where you send submissions and receive events.
pub struct Codex {
    pub(crate) tx_sub: Sender<QueuedSubmission>,
    pub(crate) rx_event: Receiver<Event>,
    // Last known status of the agent.
    pub(crate) agent_status: watch::Receiver<AgentStatus>,
    pub(crate) session: Arc<Session>,
    // Shared future for the background submission loop completion so multiple
    // callers can wait for shutdown.
    pub(crate) session_loop_termination: SessionLoopTermination,
}

pub(crate) type SessionLoopTermination = Shared<BoxFuture<'static, ()>>;

/// Wrapper returned by [`Codex::spawn`] containing the spawned [`Codex`] and
/// the unique session id.
pub struct SpawnOk {
    pub codex: Codex,
    pub thread_id: ThreadId,
}

pub(crate) struct SpawnArgs {
    pub(crate) config: Config,
    pub(crate) installation_id: String,
    pub(crate) terminal_type: String,
    pub(crate) auth_runtime: SharedAuthRuntime,
    pub(crate) provider_auth_manager: Option<SharedModelProviderAuthManager>,
    pub(crate) model_transport_state: Arc<ModelTransportStateRegistry>,
    pub(crate) model_provider_factory: SharedModelProviderFactory,
    pub(crate) api_runtime_factory: SharedApiRuntimeFactory,
    pub(crate) session_telemetry_factory: SharedSessionTelemetryFactory,
    pub(crate) memory_tool_developer_instructions_provider:
        SharedMemoryToolDeveloperInstructionsProvider,
    pub(crate) hook_runtime_factory: SharedHookRuntimeFactory,
    pub(crate) sandbox_runtime: SharedSandboxRuntime,
    pub(crate) environment_manager: Arc<dyn ExecEnvironmentProvider>,
    pub(crate) skill_service: SharedSkillServiceApi,
    pub(crate) mcp_service: Arc<dyn McpServiceApi>,
    pub(crate) mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
    pub(crate) mcp_connection_runtime_factory: Arc<dyn McpConnectionRuntimeFactory>,
    pub(crate) network_proxy_runtime_factory: SharedNetworkProxyRuntimeFactory,
    pub(crate) command_service_api: Arc<dyn command_service_api::CommandServiceApi>,
    pub(crate) extensions: Arc<extension_api::ExtensionRegistry<config_service::Config>>,
    pub(crate) conversation_history: InitialHistory,
    pub(crate) session_source: SessionSource,
    pub(crate) thread_source: Option<ThreadSource>,
    pub(crate) root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    pub(crate) root_agent_metadata: Option<agent_runtime::AgentMetadata>,
    pub(crate) agent_control: AgentControl,
    pub(crate) dynamic_tools: Vec<DynamicToolSpec>,
    pub(crate) persist_extended_history: bool,
    pub(crate) metrics_service_name: Option<String>,
    pub(crate) inherited_shell_snapshot: Option<Arc<ShellSnapshot>>,
    pub(crate) inherited_exec_policy: Option<Arc<ExecPolicyManager>>,
    pub(crate) exec_policy_loader: Arc<dyn ExecPolicyLoader>,
    /// Parent rollout trace used only to derive fresh spawned child traces.
    ///
    /// Root sessions and non-thread-spawn subagents pass a disabled context;
    /// `Session::new` creates the root trace itself when rollout tracing is enabled.
    pub(crate) parent_rollout_thread_trace: ThreadTraceContext,
    pub(crate) user_shell_override: Option<shell::Shell>,
    pub(crate) parent_trace: Option<W3cTraceContext>,
    pub(crate) environment_selections: ResolvedTurnEnvironments,
    pub(crate) analytics_events_client: Option<AnalyticsEventsClient>,
    pub(crate) thread_store: Arc<dyn ThreadStore>,
    pub(crate) state_db: Option<StateDbHandle>,
    pub(crate) live_thread_factory: Arc<dyn LiveThreadFactory>,
    pub(crate) attestation_provider: Option<Arc<dyn AttestationProvider>>,
    pub(crate) active_event_subscriptions: Arc<crate::ActiveEventSubscriptionTracker>,
    pub(crate) openai_file_uploader: SharedOpenAiFileUploader,
    pub(crate) code_mode_service: Arc<dyn CodeModeRuntimeService>,
    pub(crate) code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
    pub(crate) approval_service: Arc<dyn ApprovalServiceApi>,
    pub(crate) goal_service: Arc<dyn goal_service_api::GoalServiceApi>,
    pub(crate) tool_service: Arc<crate::ToolServiceApi>,
    pub(crate) startup_prewarm_policy: crate::StartupPrewarmPolicy,
    /// Spawn id shared with the outer `spawn_thread_with_source` restore event
    /// (see `RestoreTimings::spawn_id`). `None` on call sites that do not
    /// correlate with a restore (delegate, tests); then the event simply omits
    /// the field.
    pub(crate) spawn_id: Option<protocol::ThreadId>,
}

pub(crate) const INITIAL_SUBMIT_ID: &str = "";
pub(crate) const SUBMISSION_CHANNEL_CAPACITY: usize = 512;
/// T69-61: a submission that cannot even be enqueued (the session loop is
/// stuck inside one op, e.g. a pending-input route waiting on a long-held
/// turn lock) used to await the bounded channel forever. That hung
/// `thread/input` and with it the caller's whole MCP connection. Bound it.
pub(crate) const SUBMISSION_SEND_TIMEOUT: Duration = Duration::from_secs(30);
/// A submission that waited at least this long to enqueue is logged as WARN so
/// a stalled session loop is visible before it turns into a timeout.
pub(crate) const SUBMISSION_SEND_SLOW_WARN: Duration = Duration::from_secs(2);
pub(crate) const CYBER_VERIFY_URL: &str = "https://chatgpt.com/cyber";
pub(crate) const CYBER_SAFETY_URL: &str =
    "https://developers.openai.com/codex/concepts/cyber-safety";

fn initial_agent_status_from_history(initial_history: &InitialHistory) -> AgentStatus {
    let InitialHistory::Resumed(resumed) = initial_history else {
        return AgentStatus::PendingInit;
    };
    resumed
        .history
        .iter()
        .filter_map(|item| match item {
            RolloutItem::EventMsg(event) => agent_status_from_event(event),
            _ => None,
        })
        .next_back()
        .filter(is_final)
        .unwrap_or(AgentStatus::PendingInit)
}

/// Owns a live thread while session initialization is still fallible.
pub(crate) struct LiveThreadInitGuard {
    live_thread: Option<SharedLiveThread>,
}

impl LiveThreadInitGuard {
    pub(crate) fn new(live_thread: Option<SharedLiveThread>) -> Self {
        Self { live_thread }
    }

    pub(crate) fn as_ref(&self) -> Option<&SharedLiveThread> {
        self.live_thread.as_ref()
    }

    pub(crate) fn commit(&mut self) {
        self.live_thread = None;
    }

    pub(crate) async fn discard(&mut self) {
        let Some(live_thread) = self.live_thread.take() else {
            return;
        };
        if let Err(err) = live_thread.discard().await {
            warn!("failed to discard thread persistence for failed session init: {err}");
        }
    }
}

impl Drop for LiveThreadInitGuard {
    fn drop(&mut self) {
        let Some(live_thread) = self.live_thread.take() else {
            return;
        };
        let Ok(handle) = tokio::runtime::Handle::try_current() else {
            warn!("failed to discard thread persistence for failed session init: no Tokio runtime");
            return;
        };
        handle.spawn(async move {
            if let Err(err) = live_thread.discard().await {
                warn!("failed to discard thread persistence for failed session init: {err}");
            }
        });
    }
}

impl Codex {
    /// Spawn a new [`Codex`] and initialize the session.
    pub(crate) async fn spawn(args: SpawnArgs) -> ProtocolResult<SpawnOk> {
        let parent_trace = match args.parent_trace {
            Some(trace) => {
                if context_from_w3c_trace_context(&trace).is_some() {
                    Some(trace)
                } else {
                    warn!("ignoring invalid thread spawn trace carrier");
                    None
                }
            }
            None => None,
        };
        let thread_spawn_span = info_span!("thread_spawn", otel.name = "thread_spawn");
        if let Some(trace) = parent_trace.as_ref() {
            let _ = set_parent_from_w3c_trace_context(&thread_spawn_span, trace);
        }
        // The spawn future carries large locals (Config, Session, SpawnArgs),
        // so keep it off the caller's stack instead of inlining it into every
        // caller's state machine.
        Box::pin(
            Self::spawn_internal(SpawnArgs {
                parent_trace,
                ..args
            })
            .instrument(thread_spawn_span),
        )
        .await
    }

    async fn spawn_internal(args: SpawnArgs) -> ProtocolResult<SpawnOk> {
        let SpawnArgs {
            config,
            installation_id,
            terminal_type,
            auth_runtime,
            provider_auth_manager,
            model_transport_state,
            model_provider_factory,
            api_runtime_factory,
            session_telemetry_factory,
            environment_manager,
            sandbox_runtime,
            skill_service,
            mcp_service,
            mcp_auth_runtime,
            mcp_connection_runtime_factory,
            network_proxy_runtime_factory,
            command_service_api,
            hook_runtime_factory,
            extensions,
            conversation_history,
            session_source,
            thread_source,
            root_thread_mode,
            root_agent_metadata,
            agent_control,
            dynamic_tools,
            persist_extended_history,
            metrics_service_name,
            inherited_shell_snapshot,
            user_shell_override,
            inherited_exec_policy,
            exec_policy_loader,
            parent_rollout_thread_trace,
            parent_trace: _,
            environment_selections,
            analytics_events_client,
            thread_store,
            state_db,
            live_thread_factory,
            attestation_provider,
            active_event_subscriptions,
            openai_file_uploader,
            code_mode_service,
            code_mode_runtime_factory,
            approval_service,
            goal_service,
            tool_service,
            memory_tool_developer_instructions_provider,
            startup_prewarm_policy,
            spawn_id,
        } = args;
        let (tx_sub, rx_sub) = async_channel::bounded(SUBMISSION_CHANNEL_CAPACITY);
        let (tx_event, rx_event) = async_channel::unbounded();
        let fs = environment_selections.primary_filesystem();
        let mut spawn_phases = SpawnPhases::start();
        spawn_phases.spawn_id = spawn_id;
        let skills_input = build_skill_service_input_from_config(&config);
        // Prewarm the skill cache off the spawn critical path: the first turn
        // loads the same config-keyed entry in `new_turn_from_configuration`,
        // so awaiting here only delayed the resume ack by a cold scan this
        // function never consumed. `SkillService` single-flight (see
        // `skill-service/src/manager.rs`) coalesces this with the turn's
        // concurrent load when they share a key (same primary environment and
        // cwd); a turn that overrides either pays a second, still-correct scan.
        // Parse errors are logged once per completed prewarm, and a panic here
        // no longer fails the resume — the turn's retry surfaces it instead.
        let prewarm_skill_service = Arc::clone(&skill_service);
        let prewarm_skills = async move {
            let loaded = prewarm_skill_service
                .skills_for_config(&skills_input, fs)
                .await;
            for err in &loaded.errors {
                error!(
                    "failed to load skill {}: {}",
                    err.path.display(),
                    err.message
                );
            }
        };
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            handle.spawn(prewarm_skills);
        } else {
            // Polled off a tokio executor (some tests): warm inline so skill
            // errors are still observed.
            futures::executor::block_on(prewarm_skills);
        }
        spawn_phases.mark(SpawnPhase::SkillsPrewarmDispatch);

        let user_instructions = AgentsMdManager::new(&config)
            .user_instruction_assembly_with_fs(LOCAL_FS.as_ref())
            .await;
        spawn_phases.mark(SpawnPhase::UserInstructions);

        let exec_policy = if is_guardian_reviewer_source(&session_source) {
            // Guardian review should rely on the built-in shell safety checks,
            // not on caller-provided exec-policy rules that could shape the
            // reviewer or silently auto-approve commands.
            Arc::new(ExecPolicyManager::default())
        } else if let Some(exec_policy) = &inherited_exec_policy {
            Arc::clone(exec_policy)
        } else {
            Arc::new(
                ExecPolicyManager::load(&config.config_layer_stack, exec_policy_loader.as_ref())
                    .await
                    .map_err(|err| ProtocolErr::Fatal(format!("failed to load rules: {err}")))?,
            )
        };
        spawn_phases.mark(SpawnPhase::ExecPolicy);

        let config = Arc::new(config);
        let models_manager_config = config.to_models_manager_config();
        let model_service = Arc::new(ModelService::from_runtime_deps_with_transport_state(
            ModelServiceRuntimeDeps {
                codex_home: config.codex_home.to_path_buf(),
                config_model_catalog: config.model_catalog.clone(),
                api_runtime_factory: Arc::clone(&api_runtime_factory),
                provider_auth_manager: provider_auth_manager.clone(),
                model_provider_factory: Arc::clone(&model_provider_factory),
                default_provider_id: Some(config.model_provider_id.clone()),
                default_provider: Some(config.model_provider.clone()),
                providers_by_id: config.model_providers.clone(),
                model_context_window: models_manager_config.model_context_window,
                tool_output_token_limit: models_manager_config.tool_output_token_limit,
                base_instructions: models_manager_config.base_instructions,
                personality_enabled: models_manager_config.personality_enabled,
                model_metadata_overrides: models_manager_config.model_metadata_overrides,
                model_supports_reasoning_summaries: models_manager_config
                    .model_supports_reasoning_summaries,
                attestation_provider: attestation_provider.clone(),
            },
            Arc::clone(&model_transport_state),
        ));
        let refresh = if session_source.is_non_root_agent() {
            ModelCatalogRefresh::Offline
        } else {
            ModelCatalogRefresh::OnlineIfUncached
        };
        let mut catalog_timing = CatalogTiming::start();
        if config.model.is_none() || !matches!(refresh, ModelCatalogRefresh::Offline) {
            let _ = model_service
                .list_models(ListModelsRequest {
                    include_hidden: true,
                    refresh,
                })
                .await;
            catalog_timing.mark(CatalogPhase::ListModels);
        }
        let resolved_model = model_service
            .resolve_default_model(ResolveDefaultModelRequest {
                selection: ModelSelectionPolicy {
                    requested_model: config.model.clone(),
                    provider_hint: Some(config.model_provider_id.clone()),
                    allow_default_fallback: true,
                    refresh,
                },
            })
            .await;
        catalog_timing.mark(CatalogPhase::ResolveDefaultModel);
        // Emit before surfacing the error so a failed lookup is attributable too.
        catalog_timing.emit(&config.model_provider_id, refresh, resolved_model.is_ok());
        let model = resolved_model
            .map_err(|err| ProtocolErr::Fatal(format!("failed to resolve default model: {err}")))?
            .map(|preset| preset.model)
            .unwrap_or_else(|| config.model.clone().unwrap_or_default());

        // Resolve base instructions for the session. Priority order:
        // 1. config.base_instructions override
        // 2. conversation history => session_meta.base_instructions
        // 3. base_instructions for current model
        let model_info = model_service
            .get_model_info(model.as_str())
            .await
            .map_err(|err| ProtocolErr::Fatal(format!("failed to resolve model info: {err}")))?;
        let base_instructions = config
            .base_instructions
            .clone()
            .or_else(|| conversation_history.get_base_instructions().map(|s| s.text))
            .or_else(|| {
                root_agent_metadata
                    .as_ref()
                    .and_then(|metadata| metadata.applied_base_instructions.clone())
            })
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality));
        // History carries only the rendered instruction text, not the role
        // metadata that produced it. A bare `agent_role` name or a
        // description-only role is stale metadata and cannot prove the base
        // came from a role. Only non-empty role instructions can alter the
        // applied base, either directly or through a legacy rendered base.
        let history_base = conversation_history.get_base_instructions();
        let history_has_agent_role_base = history_base.as_ref().is_some_and(|base| {
            let base_text = base.text.trim();
            root_agent_metadata.as_ref().is_some_and(|metadata| {
                let role_instructions_present = metadata
                    .agent_role_instructions
                    .as_deref()
                    .is_some_and(|instructions| !instructions.trim().is_empty());
                role_instructions_present
                    && (metadata
                        .agent_role_instructions
                        .as_deref()
                        .is_some_and(|instructions| instructions.trim() == base_text)
                        && metadata
                            .applied_base_instructions
                            .as_deref()
                            .is_none_or(|applied| applied.trim() == base_text)
                        || metadata
                            .applied_base_instructions
                            .as_deref()
                            .is_some_and(|applied| applied.trim() == base_text))
            })
        });
        let base_instructions_without_agent_role = config
            .base_instructions
            .clone()
            .or_else(|| {
                conversation_history
                    .get_base_instructions()
                    .map(|s| s.text)
                    .filter(|_| !history_has_agent_role_base)
            })
            .or_else(|| {
                root_agent_metadata.as_ref().is_some_and(|metadata| {
                    metadata
                        .agent_role_instructions
                        .as_deref()
                        .is_some_and(|instructions| !instructions.trim().is_empty())
                })
                    .then(|| model_info.get_model_instructions(config.personality))
            })
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality));

        // Respect thread-start tools. When missing (resumed/forked threads), read from the db
        // first, then fall back to rollout-file tools.
        let persisted_tools = if dynamic_tools.is_empty() {
            let thread_id = match &conversation_history {
                InitialHistory::Resumed(resumed) => Some(resumed.conversation_id),
                InitialHistory::Forked(_) => conversation_history.forked_from_id(),
                InitialHistory::New | InitialHistory::Cleared => None,
            };
            match thread_id {
                Some(thread_id) => {
                    let state_db_ctx = if config.ephemeral {
                        None
                    } else {
                        state_db.clone()
                    };
                    rollout::state_db::get_dynamic_tools(
                        state_db_ctx.as_deref(),
                        thread_id,
                        "codex_spawn",
                    )
                    .await
                }
                None => None,
            }
        } else {
            None
        };
        let dynamic_tools = if dynamic_tools.is_empty() {
            persisted_tools
                .or_else(|| conversation_history.get_dynamic_tools())
                .unwrap_or_default()
        } else {
            dynamic_tools
        };
        // TODO (aibrahim): Consolidate config.model and config.model_reasoning_effort into config.collaboration_mode
        // to avoid extracting these fields separately and constructing CollaborationMode here.
        let collaboration_mode = CollaborationMode {
            mode: ModeKind::Default,
            settings: Settings {
                model: model.clone(),
                reasoning_effort: config.model_reasoning_effort.clone(),
                developer_instructions: None,
            },
        };
        let auth_runtime_ref: &dyn AuthRuntime = auth_runtime.as_ref();
        let uses_enterprise_default_service_tier = auth_runtime_ref
            .telemetry_snapshot()
            .uses_enterprise_default_service_tier;
        let service_tier = resolve_session_service_tier(
            config.service_tier.clone(),
            config.notices.fast_default_opt_out.unwrap_or(false),
            uses_enterprise_default_service_tier,
            config.features.enabled(Feature::FastMode),
        );
        let session_configuration = SessionConfiguration {
            provider: config.model_provider.clone(),
            collaboration_mode,
            model_reasoning_summary: config.model_reasoning_summary,
            service_tier,
            developer_instructions: config.developer_instructions.clone(),
            agent_role_description: root_agent_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role_description.clone()),
            agent_role_instructions: root_agent_metadata
                .as_ref()
                .and_then(|metadata| metadata.agent_role_instructions.clone()),
            agent_role_file_path: None,
            user_instructions,
            personality: config.personality,
            base_instructions,
            base_instructions_without_agent_role,
            compact_prompt: config.compact_prompt.clone(),
            approval_policy: config.permissions.approval_policy.clone(),
            approval_policy_is_session_override:
                SessionConfiguration::approval_policy_is_session_override(&config),
            approvals_reviewer: config.approvals_reviewer,
            permission_profile_state: session_permission_profile_state_from_config(&config)?,
            permission_profile_is_session_override:
                SessionConfiguration::permission_profile_is_session_override(&config),
            windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
            cwd: config.cwd.clone(),
            workspace_roots: config.workspace_roots.clone(),
            codex_home: config.codex_home.clone(),
            thread_name: None,
            environments: environment_selections.to_selections(),
            original_config_do_not_use: Arc::clone(&config),
            metrics_service_name,
            terminal_type,
            app_server_client_name: None,
            app_server_client_version: None,
            session_source,
            thread_source,
            root_thread_mode,
            root_agent_metadata,
            dynamic_tools,
            persist_extended_history,
            inherited_shell_snapshot,
            user_shell_override,
        };

        // Generate a unique ID for the lifetime of this Codex session.
        let session_source_clone = session_configuration.session_source.clone();
        let initial_agent_status = initial_agent_status_from_history(&conversation_history);
        let (agent_status_tx, agent_status_rx) = watch::channel(initial_agent_status);
        // Read the resumed thread id before `conversation_history` moves into
        // `Session::new`, so the phase event can be tied to the resumed thread.
        let spawn_thread_id = match &conversation_history {
            InitialHistory::Resumed(resumed) => Some(resumed.conversation_id),
            _ => None,
        };

        // The catalog lookups above emit their own `session_catalog_lookup`
        // event, so only measure `Session::new` itself here.
        spawn_phases.restart_lap();
        // The only gate for these clocks. `None` when tracing is off, which makes
        // every downstream site skip its `Instant::now()`.
        let mut session_init_timings = session_init_sink(spawn_phases.enabled);
        let session_result = Session::new(
            session_configuration,
            config.clone(),
            installation_id,
            auth_runtime,
            provider_auth_manager,
            model_transport_state,
            model_provider_factory,
            exec_policy,
            exec_policy_loader,
            tx_event.clone(),
            agent_status_tx.clone(),
            conversation_history,
            session_source_clone,
            skill_service,
            mcp_service,
            mcp_auth_runtime,
            mcp_connection_runtime_factory,
            api_runtime_factory,
            session_telemetry_factory,
            memory_tool_developer_instructions_provider,
            model_service,
            hook_runtime_factory,
            sandbox_runtime,
            network_proxy_runtime_factory,
            command_service_api,
            extensions,
            agent_control,
            environment_manager,
            analytics_events_client,
            thread_store,
            state_db,
            live_thread_factory,
            parent_rollout_thread_trace,
            attestation_provider,
            active_event_subscriptions,
            openai_file_uploader,
            code_mode_service,
            code_mode_runtime_factory,
            approval_service,
            goal_service,
            tool_service,
            startup_prewarm_policy,
            session_init_timings.as_mut(),
        )
        .await;
        spawn_phases.record_session_init(session_init_timings);
        spawn_phases.mark(SpawnPhase::SessionNew);
        // New/forked threads only learn their id from the created session, so
        // prefer that and fall back to the resumed id when creation failed.
        let spawn_thread_id = session_result
            .as_ref()
            .ok()
            .map(|session| session.conversation_id)
            .or(spawn_thread_id);
        spawn_phases.emit(
            &config.model_provider_id,
            spawn_thread_id,
            session_result.is_ok(),
            startup_prewarm_policy,
        );
        let session = session_result.map_err(|e| {
            error!("Failed to create session: {e:#}");
            map_session_init_error(&e, &config.codex_home)
        })?;
        let thread_id = session.conversation_id;

        // This task will run until Op::Shutdown is received.
        let session_for_loop = Arc::clone(&session);
        let receiver = SubmissionReceiver(rx_sub);
        let session_loop_handle = tokio::spawn(async move {
            submission_loop(session_for_loop, config, receiver)
                .instrument(info_span!("session_loop", thread_id = %thread_id))
                .await;
        });
        let codex = Codex {
            tx_sub,
            rx_event,
            agent_status: agent_status_rx,
            session,
            session_loop_termination: session_loop_termination_from_handle(session_loop_handle),
        };

        Ok(SpawnOk { codex, thread_id })
    }

    /// Submit the `op` wrapped in a `Submission` with a unique ID.
    pub async fn submit(&self, op: Op) -> ProtocolResult<String> {
        self.submit_with_trace(op, /*trace*/ None).await
    }

    pub async fn submit_with_trace(
        &self,
        op: Op,
        trace: Option<W3cTraceContext>,
    ) -> ProtocolResult<String> {
        let id = Uuid::now_v7().to_string();
        let sub = Submission {
            id: id.clone(),
            op,
            trace,
        };
        self.submit_with_id(sub).await?;
        Ok(id)
    }

    /// Use sparingly: prefer `submit()` so Codex is responsible for generating
    /// unique IDs for each submission.
    pub async fn submit_with_id(&self, mut sub: Submission) -> ProtocolResult<()> {
        if sub.trace.is_none() {
            sub.trace = current_span_w3c_trace_context();
        }
        let op_kind = sub.op.kind();
        let queued = QueuedSubmission::new(sub, &self.session);
        send_submission_bounded(&self.tx_sub, queued, op_kind, SUBMISSION_SEND_TIMEOUT).await
    }

    /// Persist a thread-level memory mode update for the active session.
    ///
    /// This is a local-only operation that updates rollout metadata directly
    /// and does not involve the model.
    pub async fn set_thread_memory_mode(
        &self,
        mode: protocol::protocol::ThreadMemoryMode,
    ) -> anyhow::Result<()> {
        handlers::persist_thread_memory_mode_update(&self.session, mode).await
    }

    pub async fn shutdown_and_wait(&self) -> ProtocolResult<()> {
        let session_loop_termination = self.session_loop_termination.clone();
        match self.submit(Op::Shutdown).await {
            Ok(_) => {}
            Err(ProtocolErr::InternalAgentDied) => {}
            Err(err) => return Err(err),
        }
        session_loop_termination.await;
        Ok(())
    }

    pub async fn next_event(&self) -> ProtocolResult<Event> {
        let event = self
            .rx_event
            .recv()
            .await
            .map_err(|_| ProtocolErr::InternalAgentDied)?;
        Ok(event)
    }

    pub async fn steer_input(
        &self,
        input: Vec<UserInput>,
        expected_turn_id: Option<&str>,
        responsesapi_client_metadata: Option<HashMap<String, String>>,
    ) -> Result<String, SteerInputError> {
        self.session
            .steer_input(input, expected_turn_id, responsesapi_client_metadata)
            .await
    }

    pub(crate) async fn set_app_server_client_info(
        &self,
        app_server_client_name: Option<String>,
        app_server_client_version: Option<String>,
        mcp_elicitations_auto_deny: bool,
    ) -> ConstraintResult<()> {
        self.session
            .update_settings(SessionSettingsUpdate {
                app_server_client_name,
                app_server_client_version,
                ..Default::default()
            })
            .await?;
        let mcp_connection_manager = self.session.services.mcp_connection_manager.read().await;
        mcp_connection_manager.set_elicitations_auto_deny(mcp_elicitations_auto_deny);
        Ok(())
    }

    pub(crate) async fn agent_status(&self) -> AgentStatus {
        self.agent_status.borrow().clone()
    }

    pub(crate) async fn thread_config_snapshot(&self) -> ThreadConfigSnapshot {
        self.session.thread_config_snapshot().await
    }

    pub(crate) async fn thread_environment_selections(&self) -> Vec<TurnEnvironmentSelection> {
        let state = self.session.state.lock().await;
        state.session_configuration.environments.clone()
    }

    pub(crate) fn state_db(&self) -> Option<state_db::StateDbHandle> {
        self.session.state_db()
    }

    pub(crate) fn enabled(&self, feature: Feature) -> bool {
        self.session.enabled(feature)
    }
}

#[allow(clippy::manual_async_fn)]
impl thread_service_api::SessionCommandHandle for Codex {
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
        Codex::submit_with_id(self, submission)
    }

    fn shutdown(&self) -> impl std::future::Future<Output = ProtocolResult<()>> + Send + '_ {
        self.shutdown_and_wait()
    }

    fn append_conversation_item(
        &self,
        item: ResponseItem,
    ) -> impl std::future::Future<Output = ProtocolResult<String>> + Send + '_ {
        async move {
            let submission_id = uuid::Uuid::new_v4().to_string();
            let should_start_turn = self
                .session
                .enqueue_async_input(PendingInputItem::from(item))
                .await;
            if should_start_turn {
                self.session.maybe_start_turn_for_pending_work().await;
            }
            Ok(submission_id)
        }
    }
}

#[cfg(test)]
mod spawn_phase_tests {
    use super::*;
    use std::sync::Mutex as StdMutex;

    struct ResetGate(std::path::PathBuf);

    impl Drop for ResetGate {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(self.0.join("diagnostics/performance-timings.flag"));
            model_service::initialize_performance_timings(&self.0);
        }
    }

    fn capture() -> (Arc<StdMutex<Vec<u8>>>, tracing::subscriber::DefaultGuard) {
        #[derive(Clone)]
        struct Capture(Arc<StdMutex<Vec<u8>>>);
        impl std::io::Write for Capture {
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let captured = Arc::new(StdMutex::new(Vec::new()));
        let writer = Capture(Arc::clone(&captured));
        let subscriber = tracing_subscriber::fmt()
            .without_time()
            .with_ansi(false)
            .with_writer(move || writer.clone())
            .finish();
        (captured, tracing::subscriber::set_default(subscriber))
    }

    fn emit_one(thread_id: Option<ThreadId>, policy: crate::StartupPrewarmPolicy) {
        let mut phases = SpawnPhases::start();
        phases.mark(SpawnPhase::SessionNew);
        phases.emit("test-provider", thread_id, true, policy);
    }

    fn emit_one_with_spawn_id(
        thread_id: Option<ThreadId>,
        spawn_id: Option<ThreadId>,
    ) -> String {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/performance-timings.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        let _reset = ResetGate(home.path().to_path_buf());
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_performance_timings(home.path());
        let (captured, _guard) = capture();
        let mut phases = SpawnPhases::start();
        phases.spawn_id = spawn_id;
        phases.mark(SpawnPhase::SessionNew);
        phases.emit(
            "test-provider",
            thread_id,
            true,
            crate::StartupPrewarmPolicy::Schedule,
        );
        let bytes = captured.lock().unwrap().clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    fn emit_one_with_stored_head_split(
        split: Option<(std::time::Duration, std::time::Duration, std::time::Duration)>,
    ) -> String {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/performance-timings.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        let _reset = ResetGate(home.path().to_path_buf());
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_performance_timings(home.path());
        let (captured, _guard) = capture();
        let mut phases = SpawnPhases::start();
        let mut timings = SessionInitTimings::default();
        timings.setup_stored_head = Some(std::time::Duration::from_millis(7));
        if let Some((queue, body, leg_gap)) = split {
            timings.setup_stored_head_queue = Some(queue);
            timings.setup_stored_head_body = Some(body);
            timings.setup_stored_head_leg_gap = Some(leg_gap);
        }
        phases.record_session_init(Some(timings));
        phases.mark(SpawnPhase::SessionNew);
        phases.emit(
            "test-provider",
            Some(ThreadId::new()),
            true,
            crate::StartupPrewarmPolicy::Schedule,
        );
        let bytes = captured.lock().unwrap().clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// The session_setup sub-laps that replaced the old unaccounted remainder
    /// must be emitted whenever they were measured, so the 52 ms black box can
    /// be split from a single log row.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_emit_session_setup_sublaps() {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/performance-timings.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        let _reset = ResetGate(home.path().to_path_buf());
        std::fs::write(&flag, b"1").unwrap();
        model_service::initialize_performance_timings(home.path());
        let (captured, _guard) = capture();
        let mut phases = SpawnPhases::start();
        let mut timings = SessionInitTimings::default();
        timings.setup_rollout_path = Some(std::time::Duration::from_millis(1));
        timings.setup_role_file = Some(std::time::Duration::from_millis(2));
        timings.setup_telemetry = Some(std::time::Duration::from_millis(3));
        timings.setup_shell = Some(std::time::Duration::from_millis(4));
        timings.setup_session_state = Some(std::time::Duration::from_millis(5));
        timings.setup_services = Some(std::time::Duration::from_millis(6));
        timings.setup_presentation = Some(std::time::Duration::from_millis(7));
        timings.setup_session_construct = Some(std::time::Duration::from_millis(8));
        phases.record_session_init(Some(timings));
        phases.mark(SpawnPhase::SessionNew);
        phases.emit(
            "test-provider",
            Some(ThreadId::new()),
            true,
            crate::StartupPrewarmPolicy::Schedule,
        );
        let bytes = captured.lock().unwrap().clone();
        let logged = String::from_utf8_lossy(&bytes).into_owned();
        for field in [
            "setup_rollout_path_ms=",
            "setup_role_file_ms=",
            "setup_telemetry_ms=",
            "setup_shell_ms=",
            "setup_session_state_ms=",
            "setup_services_ms=",
            "setup_presentation_ms=",
            "setup_session_construct_ms=",
        ] {
            assert!(
                logged.contains(field),
                "{field} must be emitted when measured: {logged}"
            );
        }
    }

    /// The stored-head split must be emitted when present (so queue vs body can
    /// be read from the log) and omitted entirely when `None`, so a normal
    /// install or a fresh spawn does not log a fake zero.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_emit_stored_head_split_only_when_present() {
        // 15 + 6 - 14 == 7 == setup_stored_head, a deliberately self-consistent
        // split so the sample mirrors a real reconciled row.
        let split = emit_one_with_stored_head_split(Some((
            std::time::Duration::from_millis(15),
            std::time::Duration::from_millis(6),
            std::time::Duration::from_millis(14),
        )));
        assert!(
            split.contains("setup_stored_head_queue_ms="),
            "queue split must be emitted when present: {split}"
        );
        assert!(
            split.contains("setup_stored_head_body_ms="),
            "body split must be emitted when present: {split}"
        );
        assert!(
            split.contains("setup_stored_head_leg_gap_ms="),
            "leg-gap split must be emitted when present: {split}"
        );

        let absent = emit_one_with_stored_head_split(None);
        assert!(
            !absent.contains("setup_stored_head_queue_ms="),
            "a None split must omit the queue field: {absent}"
        );
        assert!(
            !absent.contains("setup_stored_head_body_ms="),
            "a None split must omit the body field: {absent}"
        );
        assert!(
            !absent.contains("setup_stored_head_leg_gap_ms="),
            "a None split must omit the leg-gap field: {absent}"
        );
    }

    fn run_gated(thread_id: Option<ThreadId>, enabled: bool) -> String {
        run_gated_with_policy(thread_id, enabled, crate::StartupPrewarmPolicy::Schedule)
    }

    fn run_gated_with_policy(
        thread_id: Option<ThreadId>,
        enabled: bool,
        policy: crate::StartupPrewarmPolicy,
    ) -> String {
        let home = tempfile::tempdir().unwrap();
        let flag = home.path().join("diagnostics/performance-timings.flag");
        std::fs::create_dir_all(flag.parent().unwrap()).unwrap();
        let _reset = ResetGate(home.path().to_path_buf());
        if enabled {
            std::fs::write(&flag, b"1").unwrap();
        }
        model_service::initialize_performance_timings(home.path());
        let (captured, _guard) = capture();
        emit_one(thread_id, policy);
        let bytes = captured.lock().unwrap().clone();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_record_bare_thread_uuid() {
        let thread_id = ThreadId::new();
        let logged = run_gated(Some(thread_id), true);
        assert!(
            logged.contains("event=\"session_spawn_phases\""),
            "phase event missing: {logged}"
        );
        assert!(
            logged.contains(&format!("thread_id={thread_id}")),
            "thread_id must be the bare uuid, not Debug: {logged}"
        );
        assert!(
            !logged.contains("ThreadId {"),
            "thread_id must not be Debug-formatted: {logged}"
        );
        assert!(
            logged.contains("total_ms=") && logged.contains("unaccounted_ms="),
            "total/unaccounted must be present: {logged}"
        );
        assert!(
            logged.contains("trigger=\"turn\""),
            "a Schedule (turn) spawn must be labelled trigger=turn: {logged}"
        );
    }

    /// The shared `spawn_id` is the only exact link between this inner event
    /// and the outer restore event; wall-clock pairing is unreliable. It must
    /// be emitted verbatim when set, and omitted entirely when `None`.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_emit_shared_spawn_id() {
        let spawn_id = ThreadId::new();
        let logged = emit_one_with_spawn_id(Some(ThreadId::new()), Some(spawn_id));
        assert!(
            logged.contains(&format!("spawn_id={spawn_id}")),
            "spawn_id must be emitted verbatim: {logged}"
        );
        let absent = emit_one_with_spawn_id(Some(ThreadId::new()), None);
        assert!(
            !absent.contains("spawn_id="),
            "a None spawn_id must omit the field entirely: {absent}"
        );
    }

    /// The trigger label is the only thing that distinguishes a `turn/start`
    /// cold restore from a read-only one on the same thread. Without it, two
    /// resume spawns for one thread are indistinguishable in the log.
    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_label_defer_as_read_trigger() {
        let thread_id = ThreadId::new();
        let logged =
            run_gated_with_policy(Some(thread_id), true, crate::StartupPrewarmPolicy::Defer);
        assert!(
            logged.contains("trigger=\"read\""),
            "a Defer (read) spawn must be labelled trigger=read: {logged}"
        );
        assert!(
            !logged.contains("trigger=\"turn\""),
            "a Defer (read) spawn must not be labelled turn: {logged}"
        );
    }

    #[test]
    #[serial_test::serial(compact_trigger_trace)]
    fn spawn_phases_are_silent_when_gate_is_off() {
        let logged = run_gated(Some(ThreadId::new()), false);
        assert!(
            !logged.contains("session_spawn_phases"),
            "gate off must not log: {logged}"
        );
    }

    /// Guards the gate itself, not just the log line: with tracing off the sink
    /// is `None`, which is what makes every downstream site skip its clock read.
    #[test]
    fn session_init_sink_is_absent_when_the_trace_gate_is_off() {
        assert!(session_init_sink(false).is_none());
        let enabled = session_init_sink(true).expect("gate on must provide a sink");
        assert!(enabled.thread_persistence.is_none());
        assert!(enabled.state_db.is_none());
        assert!(enabled.auth_mcp.is_none());
        assert!(enabled.auth_snapshot.is_none());
        assert!(enabled.effective_servers.is_none());
        assert!(enabled.compute_auth_statuses.is_none());
        assert!(enabled.initial_history_kind.is_none());
        assert!(enabled.live_thread_create.is_none());
        assert!(enabled.live_thread_resume.is_none());
        assert!(enabled.serial_tail.is_none());
        assert!(enabled.session_setup.is_none());
        assert!(enabled.setup_model_client.is_none());
        assert!(enabled.setup_display_history.is_none());
        assert!(enabled.setup_events.is_none());
        assert!(enabled.setup_hooks.is_none());
        assert!(enabled.setup_network_proxy.is_none());
        assert!(enabled.setup_config_lock.is_none());
        assert!(enabled.setup_rollout_path.is_none());
        assert!(enabled.setup_role_file.is_none());
        assert!(enabled.setup_telemetry.is_none());
        assert!(enabled.setup_shell.is_none());
        assert!(enabled.setup_session_state.is_none());
        assert!(enabled.setup_services.is_none());
        assert!(enabled.setup_presentation.is_none());
        assert!(enabled.setup_session_construct.is_none());
        assert!(enabled.setup_stored_head.is_none());
        assert!(enabled.setup_stored_head_queue.is_none());
        assert!(enabled.setup_stored_head_body.is_none());
        assert!(enabled.setup_stored_head_leg_gap.is_none());
        assert!(enabled.mcp_runtime.is_none());
        assert!(enabled.record_initial_history.is_none());
        assert!(enabled.new_default_turn.is_none());
        assert!(enabled.initial_context.is_none());
        assert!(enabled.initial_context_build.is_none());
        assert!(enabled.ensure_materialized.is_none());
        assert!(enabled.flush_rollout.is_none());
        // The `new_default_turn` sub-laps must also start empty; a non-`None`
        // default here would emit a fake 0ms bucket on every spawn.
        assert!(enabled.turn_resolve_environments.is_none());
        assert!(enabled.turn_sync_mcp_policy.is_none());
        assert!(enabled.turn_build_config.is_none());
        assert!(enabled.turn_model_info.is_none());
        assert!(enabled.turn_role_instructions.is_none());
        assert!(enabled.turn_skills.is_none());
        assert!(enabled.turn_make_context.is_none());
        assert!(enabled.turn_prepare_provider.is_none());
        assert!(enabled.turn_tools_config.is_none());
    }
}

#[cfg(test)]
mod submission_send_tests {
    use super::*;

    fn queued(op: Op) -> QueuedSubmission {
        QueuedSubmission {
            submission: Submission {
                id: "test-submission".to_string(),
                op,
                trace: None,
            },
            admission: None,
        }
    }

    #[tokio::test]
    async fn send_submission_bounded_times_out_without_enqueuing_when_the_channel_is_full() {
        let (tx, rx) = async_channel::bounded(/*capacity*/ 1);
        tx.send(queued(Op::Interrupt))
            .await
            .expect("first submission should fit");

        let error = send_submission_bounded(
            &tx,
            queued(Op::Compact),
            "compact",
            Duration::from_millis(/*millis*/ 20),
        )
        .await
        .expect_err("a full submission channel must time out");
        assert!(
            matches!(&error, ProtocolErr::InvalidRequest(message) if message.contains("waiting for the session submission queue (compact)")),
            "unexpected error: {error}"
        );
        assert_eq!(rx.len(), 1, "the timed-out submission must not be enqueued");
    }

    #[tokio::test]
    async fn send_submission_bounded_reports_a_closed_channel() {
        let (tx, rx) = async_channel::bounded(/*capacity*/ 1);
        drop(rx);

        let error = send_submission_bounded(
            &tx,
            queued(Op::Interrupt),
            "interrupt",
            Duration::from_millis(/*millis*/ 20),
        )
        .await
        .expect_err("a closed channel must fail");
        assert!(
            matches!(error, ProtocolErr::InternalAgentDied),
            "unexpected error: {error}"
        );
    }
}
