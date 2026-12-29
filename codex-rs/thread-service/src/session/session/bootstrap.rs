use super::bootstrap_support::build_post_session_configured_events;
use super::bootstrap_support::derive_session_init_basics;
use super::bootstrap_support::load_auth_and_mcp;
use super::bootstrap_support::needs_stored_thread_head;
use super::bootstrap_support::start_session_mcp_runtime;
use super::bootstrap_support::stored_head_split;
use super::*;

impl Session {
    #[expect(clippy::await_holding_invalid_type, reason = "the state lock is held across the skill merge and display update so thread skills change atomically")]
    pub(crate) async fn merge_thread_skills(
        &self,
        additions: Vec<ThreadSkill>,
    ) -> Option<Vec<ThreadSkill>> {
        let mut state = self.state.lock().await;
        let skills = merge_thread_skills(state.thread_skills(), additions)?;
        state.set_thread_skills(skills.clone());
        self.display_presentation
            .lock()
            .await
            .skills
            .clone_from(&skills);
        Some(skills)
    }

    /// Returns the identity shared by the root thread and all descendant threads.
    pub(crate) fn session_id(&self) -> SessionId {
        self.services.agent_control.session_id()
    }

    #[instrument(name = "session_init", level = "info", skip_all)]
    #[allow(clippy::too_many_arguments)]
    #[allow(
        clippy::await_holding_invalid_type,
        reason = "session initialization must serialize access through session-owned manager guards"
    )]
    pub(crate) async fn new(
        mut session_configuration: SessionConfiguration,
        config: Arc<Config>,
        installation_id: String,
        shared_auth_runtime: SharedAuthRuntime,
        provider_auth_manager: Option<SharedModelProviderAuthManager>,
        model_transport_state: Arc<ModelTransportStateRegistry>,
        model_provider_factory: SharedModelProviderFactory,
        exec_policy: Arc<ExecPolicyManager>,
        exec_policy_loader: Arc<dyn ExecPolicyLoader>,
        tx_event: Sender<Event>,
        agent_status: watch::Sender<AgentStatus>,
        mut initial_history: InitialHistory,
        session_source: SessionSource,
        skill_service: skill_service_api::SharedSkillServiceApi,
        mcp_service: Arc<dyn McpServiceApi>,
        mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
        mcp_connection_runtime_factory: Arc<dyn McpConnectionRuntimeFactory>,
        api_runtime_factory: SharedApiRuntimeFactory,
        session_telemetry_factory: SharedSessionTelemetryFactory,
        memory_tool_developer_instructions_provider: SharedMemoryToolDeveloperInstructionsProvider,
        model_service: SharedModelServiceApi,
        hook_runtime_factory: SharedHookRuntimeFactory,
        sandbox_runtime: sandboxing_api::SharedSandboxRuntime,
        network_proxy_runtime_factory: SharedNetworkProxyRuntimeFactory,
        command_service_api: Arc<dyn CommandServiceApi>,
        extensions: Arc<extension_api::ExtensionRegistry<config_service::Config>>,
        agent_control: AgentControl,
        environment_manager: Arc<dyn ExecEnvironmentProvider>,
        analytics_events_client: Option<AnalyticsEventsClient>,
        thread_store: Arc<dyn ThreadStore>,
        state_db: Option<StateDbHandle>,
        live_thread_factory: Arc<dyn LiveThreadFactory>,
        parent_rollout_thread_trace: ThreadTraceContext,
        attestation_provider: Option<Arc<dyn AttestationProvider>>,
        active_event_subscriptions: Arc<crate::ActiveEventSubscriptionTracker>,
        openai_file_uploader: SharedOpenAiFileUploader,
        code_mode_service: Arc<dyn CodeModeRuntimeService>,
        code_mode_runtime_factory: Arc<dyn CodeModeRuntimeFactory>,
        approval_service: Arc<dyn ApprovalServiceApi>,
        goal_service: Arc<dyn GoalServiceApi>,
        tool_service: Arc<crate::ToolServiceApi>,
        startup_prewarm_policy: crate::StartupPrewarmPolicy,
        // Out-param so the three concurrent legs can be reported on the existing
        // `session_spawn_phases` event without changing any call site's shape.
        mut init_timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
    ) -> anyhow::Result<Arc<Self>> {
        debug!(
            "Configuring session: model={}; provider={:?}",
            session_configuration.collaboration_mode.model(),
            session_configuration.provider
        );
        let init = derive_session_init_basics(
            &initial_history,
            session_configuration.persist_extended_history,
        );
        // Each leg times itself. `tokio::join!` runs them concurrently, so the
        // individual values overlap; they are reported as-is (not summed) and
        // only when tracing is enabled.
        let leg_clock =
            || model_service::performance_timings_enabled().then(std::time::Instant::now);
        let thread_persistence_fut = async {
            let started = leg_clock();
            if config.ephemeral {
                Ok::<_, anyhow::Error>((None, started.map(|started| started.elapsed()), None, None))
            } else {
                // `create` and `resume` are mutually exclusive; exactly one of
                // the two timing slots is set for any given spawn.
                let kind_started = leg_clock();
                let live_thread = match &initial_history {
                    InitialHistory::New | InitialHistory::Cleared | InitialHistory::Forked(_) => {
                        let created = live_thread_factory
                            .create(
                                Arc::clone(&thread_store),
                                CreateThreadParams {
                                    thread_id: init.thread_id,
                                    forked_from_id: init.forked_from_id,
                                    source: session_source,
                                    thread_source: session_configuration.thread_source,
                                    base_instructions: BaseInstructions {
                                        text: session_configuration.base_instructions.clone(),
                                    },
                                    dynamic_tools: session_configuration.dynamic_tools.clone(),
                                    metadata: ThreadPersistenceMetadata {
                                        cwd: Some(config.cwd.to_path_buf()),
                                        model_provider: config.model_provider_id.clone(),
                                        memory_mode: if config.memories.generate_memories {
                                            ThreadMemoryMode::Enabled
                                        } else {
                                            ThreadMemoryMode::Disabled
                                        },
                                        root_agent_role: session_configuration
                                            .root_agent_metadata
                                            .as_ref()
                                            .and_then(|metadata| metadata.agent_role.clone()),
                                        root_agent_role_description: session_configuration
                                            .agent_role_description
                                            .clone(),
                                        root_agent_role_instructions: session_configuration
                                            .agent_role_instructions
                                            .clone(),
                                        root_agent_path: None,
                                        root_thread_mode: session_configuration.root_thread_mode,
                                    },
                                    event_persistence_mode: init.event_persistence_mode,
                                },
                            )
                            .await?;
                        (
                            created,
                            kind_started.map(|started| started.elapsed()),
                            None,
                        )
                    }
                    InitialHistory::Resumed(resumed_history) => {
                        let resumed = live_thread_factory
                            .resume(
                                Arc::clone(&thread_store),
                                ResumeThreadParams {
                                    thread_id: resumed_history.conversation_id,
                                    rollout_path: resumed_history.rollout_path.clone(),
                                    // The local writer only consults whether history
                                    // was already loaded; it resumes from rollout_path.
                                    history: Some(Vec::new()),
                                    include_archived: true,
                                    metadata: ThreadPersistenceMetadata {
                                        cwd: Some(config.cwd.to_path_buf()),
                                        model_provider: config.model_provider_id.clone(),
                                        memory_mode: if config.memories.generate_memories {
                                            ThreadMemoryMode::Enabled
                                        } else {
                                            ThreadMemoryMode::Disabled
                                        },
                                        root_agent_role: None,
                                        root_agent_role_description: None,
                                        root_agent_role_instructions: None,
                                        root_agent_path: None,
                                        root_thread_mode: session_configuration.root_thread_mode,
                                    },
                                    event_persistence_mode: init.event_persistence_mode,
                                },
                            )
                            .await?;
                        (
                            resumed,
                            None,
                            kind_started.map(|started| started.elapsed()),
                        )
                    }
                };
                let (live_thread, created_ms, resumed_ms) = live_thread;
                Ok((
                    Some(live_thread),
                    started.map(|started| started.elapsed()),
                    created_ms,
                    resumed_ms,
                ))
            }
        }
        .instrument(info_span!(
            "session_init.thread_persistence",
            otel.name = "session_init.thread_persistence",
            session_init.ephemeral = config.ephemeral,
        ));
        let state_db_fut = async {
            let started = leg_clock();
            let handle = if config.ephemeral { None } else { state_db };
            (handle, started.map(|started| started.elapsed()))
        }
        .instrument(info_span!(
            "session_init.state_db",
            otel.name = "session_init.state_db",
            session_init.ephemeral = config.ephemeral,
        ));

        let auth_and_mcp_fut = load_auth_and_mcp(
            Arc::clone(&shared_auth_runtime),
            Arc::clone(&config),
            Arc::clone(&mcp_service),
            Arc::clone(&mcp_auth_runtime),
        )
        .instrument(info_span!(
            "session_init.auth_mcp",
            otel.name = "session_init.auth_mcp",
        ));

        let (
            thread_persistence_result,
            (state_db_ctx, state_db_ms),
            (_, mcp_servers, auth_statuses, auth_timings),
        ) = tokio::join!(thread_persistence_fut, state_db_fut, auth_and_mcp_fut);
        // Split the timing off the result without changing how errors surface:
        // the `LiveThreadInitGuard` below still maps and propagates them.
        let (
            thread_persistence_result,
            thread_persistence_ms,
            live_thread_create_ms,
            live_thread_resume_ms,
        ) = match thread_persistence_result {
            Ok((live_thread, elapsed, created, resumed)) => {
                (Ok(live_thread), elapsed, created, resumed)
            }
            Err(err) => (Err(err), None, None, None),
        };
        if let Some(timings) = init_timings.as_deref_mut() {
            timings.thread_persistence = thread_persistence_ms;
            timings.state_db = state_db_ms;
            timings.auth_mcp = auth_timings.auth_mcp;
            timings.auth_snapshot = auth_timings.auth_snapshot;
            timings.effective_servers = auth_timings.effective_servers;
            timings.compute_auth_statuses = auth_timings.compute_auth_statuses;
            timings.live_thread_create = live_thread_create_ms;
            timings.live_thread_resume = live_thread_resume_ms;
            // `init_timings` being `Some` already means tracing is on, so this
            // needs no second gate.
            timings.initial_history_kind = Some(initial_history_kind(&initial_history));
        }

        let mut live_thread_init =
            LiveThreadInitGuard::new(thread_persistence_result.map_err(|e| {
                error!("failed to initialize thread persistence: {e:#}");
                e
            })?);
        // `sink` is `None` whenever tracing is off; the caller decides that
        // once, so `is_some()` here is the single gate.
        //
        // The serial tail writes into the same sink as the concurrent legs
        // instead of a temporary that is merged back field by field. That merge
        // was a silent data-loss seam: adding a sub-lap to `SessionInitTimings`
        // and forgetting its one copy line lost the measurement with no compile
        // error, which is what happened to the twelve `turn_*` fields. One sink
        // removes the seam instead of relying on remembering it.
        let mut sink = init_timings;
        let serial_tail_started = sink.as_ref().map(|_| std::time::Instant::now());
        let session_result: anyhow::Result<Arc<Self>> = Box::pin(async {
            // Setup lap: from the end of the concurrent join to just before the
            // MCP runtime starts. It covers building the session, hooks, model
            // client, display-history clone, and the `SessionConfigured` events.
            let session_setup_started = sink.as_ref().map(|_| std::time::Instant::now());
            let setup_rollout_path_started = sink.as_ref().map(|_| std::time::Instant::now());
            let rollout_path = if let Some(live_thread) = live_thread_init.as_ref() {
                live_thread.local_rollout_path().await?
            } else {
                None
            };
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_rollout_path_started)
            {
                timings.setup_rollout_path = Some(started.elapsed());
            }
            let setup_role_file_started = sink.as_ref().map(|_| std::time::Instant::now());
            if let Some(rollout_path) = rollout_path.as_ref() {
                if matches!(&initial_history, InitialHistory::Forked(_)) {
                    // A fork keeps the original ensure -> copy -> read ordering:
                    // the placeholder exists before the source role is copied
                    // over it, and the copied file is what gets read back.
                    let role_file_path = match crate::role_file::ensure_role_file_exists(rollout_path).await {
                        Ok(path) => path,
                        Err(err) => {
                            tracing::warn!(
                                thread_id = %init.thread_id,
                                error = %err,
                                "failed to prepare thread role file during session startup"
                            );
                            crate::role_file::role_file_path_for_rollout(rollout_path)
                        }
                    };
                    session_configuration.agent_role_file_path = Some(role_file_path);
                    if let Some(source_thread_id) = init.forked_from_id {
                        match thread_store
                            .read_thread(thread_store_api::ReadThreadParams {
                                thread_id: source_thread_id,
                                include_archived: true,
                                include_history: false,
                            })
                            .await
                        {
                            Ok(source_thread) => {
                                if let Some(source_rollout_path) = source_thread.rollout_path.as_deref()
                                    && let Err(err) = crate::role_file::copy_role_file(
                                        source_rollout_path,
                                        rollout_path,
                                    )
                                    .await
                                {
                                    tracing::warn!(
                                        thread_id = %init.thread_id,
                                        source_thread_id = %source_thread_id,
                                        error = %err,
                                        "failed to copy source thread role file into forked thread"
                                    );
                                }
                            }
                            Err(err) => {
                                tracing::warn!(
                                    thread_id = %init.thread_id,
                                    source_thread_id = %source_thread_id,
                                    error = %err,
                                    "failed to resolve source thread for role file copy during fork startup"
                                );
                            }
                        }
                    }
                    match crate::role_file::read_role_file(rollout_path).await {
                        Ok(Some(role)) => {
                            session_configuration.agent_role_description = role.description;
                            session_configuration.agent_role_instructions = role.instructions;
                        }
                        Ok(None) => {}
                        Err(err) => {
                            tracing::warn!(
                                thread_id = %init.thread_id,
                                path = %session_configuration
                                    .agent_role_file_path
                                    .as_ref()
                                    .map(|path| path.display().to_string())
                                    .unwrap_or_default(),
                                error = %err,
                                "failed to read thread role file during session startup; using durable metadata"
                            );
                        }
                    }
                } else {
                    // Cold resume of an existing thread: `role.md` is already
                    // there and unchanged, so one read covers the existence
                    // check and the content. The placeholder is only created
                    // when the read confirms it is missing.
                    match crate::role_file::ensure_and_read_role_file(rollout_path).await {
                        Ok((role_file_path, role)) => {
                            session_configuration.agent_role_file_path = Some(role_file_path);
                            if let Some(role) = role {
                                session_configuration.agent_role_description = role.description;
                                session_configuration.agent_role_instructions = role.instructions;
                            }
                        }
                        Err(err) => {
                            tracing::warn!(
                                thread_id = %init.thread_id,
                                path = %crate::role_file::role_file_path_for_rollout(rollout_path)
                                    .display()
                                    .to_string(),
                                error = %err,
                                "failed to prepare or read thread role file during session startup; using durable metadata"
                            );
                            session_configuration.agent_role_file_path = Some(
                                crate::role_file::role_file_path_for_rollout(rollout_path),
                            );
                        }
                    }
                }
            }
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_role_file_started)
            {
                timings.setup_role_file = Some(started.elapsed());
            }
            let trace_agent_path = protocol::AgentPath::root();
            let setup_telemetry_started = sink.as_ref().map(|_| std::time::Instant::now());
            let trace_task_name =
                (!trace_agent_path.is_root()).then_some(trace_agent_path.name().to_string());
            let trace_metadata = ThreadStartedTraceMetadata {
                thread_id: init.thread_id.to_string(),
                agent_path: trace_agent_path.to_string(),
                task_name: trace_task_name,
                nickname: session_configuration.session_source.get_nickname(),
                agent_role: session_configuration.session_source.get_agent_role(),
                session_source: session_configuration.session_source.clone(),
                cwd: session_configuration.cwd.to_path_buf(),
                rollout_path: rollout_path.clone(),
                model: session_configuration.collaboration_mode.model().to_string(),
                provider_name: config.model_provider_id.clone(),
                approval_policy: session_configuration.approval_policy.value().to_string(),
                sandbox_policy: format!("{:?}", session_configuration.sandbox_policy()),
            };
            let rollout_thread_trace = if matches!(
                session_configuration.session_source,
                SessionSource::SubAgent(SubAgentSource::ThreadSpawn { .. })
            ) {
                parent_rollout_thread_trace.start_child_thread_trace_or_disabled(trace_metadata)
            } else {
                ThreadTraceContext::start_root_or_disabled(trace_metadata)
            };

            let mut post_session_configured_events = build_post_session_configured_events(&config);

            let auth_runtime: &dyn AuthRuntime = shared_auth_runtime.as_ref();
            let auth_telemetry = auth_runtime.telemetry_snapshot();
            let auth_mode = auth_telemetry.auth_mode.map(TelemetryAuthMode::from);
            let account_id = auth_telemetry.account_id;
            let account_email = auth_telemetry.account_email;
            let originator = originator().value;
            let terminal_type = session_configuration.terminal_type.clone();
            let session_model = session_configuration.collaboration_mode.model().to_string();
            let auth_env_telemetry = collect_auth_env_telemetry(AuthEnvTelemetryInput {
                provider_env_key: session_configuration.provider.env_key.as_deref(),
                codex_api_key_env_enabled: auth_runtime.codex_api_key_env_enabled(),
            });
            let session_telemetry = session_telemetry_factory.create(
                SessionTelemetryCreateParams {
                    conversation_id: init.thread_id,
                    model: session_model.clone(),
                    slug: session_model.clone(),
                    account_id: account_id.clone(),
                    account_email: account_email.clone(),
                    auth_mode,
                    auth_env: auth_env_telemetry.to_otel_metadata(),
                    originator: originator.clone(),
                    log_user_prompts: config.otel.log_user_prompt,
                    terminal_type: terminal_type.clone(),
                    session_source: session_configuration.session_source.clone(),
                    metrics_service_name: session_configuration.metrics_service_name.clone(),
                },
            );
            let network_proxy_audit_metadata = NetworkProxyAuditMetadata {
                conversation_id: Some(init.thread_id.to_string()),
                app_version: Some(env!("CARGO_PKG_VERSION").to_string()),
                user_account_id: account_id,
                auth_mode: auth_mode.map(|mode| mode.to_string()),
                originator: Some(originator),
                user_email: account_email,
                terminal_type: Some(terminal_type),
                model: Some(session_model.clone()),
                slug: Some(session_model),
            };
            emit_feature_metrics(&config.features, session_telemetry.as_ref());
            session_telemetry.counter(
                THREAD_STARTED_METRIC,
                /*inc*/ 1,
                &[(
                    "is_git",
                    if get_git_repo_root(&session_configuration.cwd).is_some() {
                        "true"
                    } else {
                        "false"
                    },
                )],
            );

            let mcp_server_names: Vec<&str> = mcp_servers.keys().map(String::as_str).collect();
            session_telemetry.conversation_starts(
                config.model_provider.name.as_str(),
                session_configuration.collaboration_mode.reasoning_effort(),
                config
                    .model_reasoning_summary
                    .unwrap_or(ReasoningSummaryConfig::Auto),
                config.model_context_window,
                config.permissions.approval_policy.value(),
                config
                    .permissions
                    .legacy_sandbox_policy(session_configuration.cwd.as_path()),
                &mcp_server_names,
                config.active_profile.as_deref(),
            );

            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_telemetry_started)
            {
                timings.setup_telemetry = Some(started.elapsed());
            }
            let setup_shell_started = sink.as_ref().map(|_| std::time::Instant::now());
            let use_zsh_fork_shell = config.features.enabled(Feature::ShellZshFork);
            let mut default_shell = if let Some(user_shell_override) =
                session_configuration.user_shell_override.clone()
            {
                user_shell_override
            } else if use_zsh_fork_shell {
                let zsh_path = config.zsh_path.as_ref().ok_or_else(|| {
                    anyhow::anyhow!(
                        "zsh fork feature enabled, but `zsh_path` is not configured; set `zsh_path` in config.toml"
                    )
                })?;
                let zsh_path = zsh_path.to_path_buf();
                shell::get_shell(shell::ShellType::Zsh, Some(&zsh_path)).ok_or_else(|| {
                    anyhow::anyhow!(
                        "zsh fork feature enabled, but zsh_path `{}` is not usable; set `zsh_path` to a valid zsh executable",
                        zsh_path.display()
                    )
                })?
            } else {
                shell::default_user_shell()
            };
            let shell_snapshot_tx = if config.features.enabled(Feature::ShellSnapshot) {
                if let Some(snapshot) = session_configuration.inherited_shell_snapshot.clone() {
                    let (tx, rx) = watch::channel(Some(snapshot));
                    default_shell.shell_snapshot = rx;
                    tx
                } else {
                    ShellSnapshot::start_snapshotting(
                        config.codex_home.clone(),
                        init.thread_id,
                        session_configuration.cwd.clone(),
                        &mut default_shell,
                        session_telemetry.clone(),
                        state_db_ctx.clone(),
                    )
                }
            } else {
                let (tx, rx) = watch::channel(None);
                default_shell.shell_snapshot = rx;
                tx
            };
            if let (Some(timings), Some(started)) = (sink.as_deref_mut(), setup_shell_started) {
                timings.setup_shell = Some(started.elapsed());
            }
            // One head read serves both the thread title and the stored
            // presentation below; both consume the same `include_history =
            // false` snapshot. The read is spawned here but awaited only right
            // before the presentation is built, so its head scan overlaps the
            // hook build, model-client setup, and resumed-history clone instead
            // of blocking them. The scan semantics are unchanged. If
            // initialization returns early before that await, the handle is
            // dropped and the read is simply cancelled: no caller needs the
            // title on a failed init.
            //
            // Skipped for fresh ids (New/Cleared/Forked), whose head read would
            // always be empty; see `needs_stored_thread_head`.
            // The task also reports the split between scheduling delay
            // (`spawn -> body begin`) and the body's own duration, so a slow
            // `setup_stored_head` can be attributed to a starved worker rather
            // than the read itself. The clock is only read when tracing is on.
            let mut stored_head_split_rx: Option<
                tokio::sync::oneshot::Receiver<(std::time::Instant, std::time::Instant)>,
            > = None;
            // Spawn instant, kept to measure the concurrent-leg gap (spawn ->
            // await start) that the overlap hides from `setup_stored_head`.
            let mut stored_head_spawned_at: Option<std::time::Instant> = None;
            let stored_thread_head_task = if needs_stored_thread_head(&initial_history) {
                let parent_span = tracing::Span::current();
                let live_thread = live_thread_init.as_ref().cloned();
                let thread_store = Arc::clone(&thread_store);
                let thread_id = init.thread_id;
                let trace_split = sink.is_some();
                // Allocate the reporting channel only when tracing is on, so a
                // normal install pays nothing for the split.
                let (split_tx, spawned_at) = if trace_split {
                    let (split_tx, split_rx) = tokio::sync::oneshot::channel::<(
                        std::time::Instant,
                        std::time::Instant,
                    )>();
                    stored_head_split_rx = Some(split_rx);
                    let spawned_at = std::time::Instant::now();
                    stored_head_spawned_at = Some(spawned_at);
                    (Some(split_tx), Some(spawned_at))
                } else {
                    (None, None)
                };
                Some(tokio::spawn(
                    async move {
                        let body_begin = spawned_at.map(|_| std::time::Instant::now());
                        let stored_thread = read_stored_thread_head_for_session_init(
                            live_thread.as_deref(),
                            &thread_store,
                            thread_id,
                        )
                        .await;
                        if let (Some(split_tx), Some(body_begin)) = (split_tx, body_begin) {
                            // Receiver may be gone if init returned early; that
                            // is fine, the measurement is simply dropped.
                            let _ = split_tx.send((body_begin, std::time::Instant::now()));
                        }
                        stored_thread
                    }
                    .instrument(info_span!(
                        parent: &parent_span,
                        "session_init.thread_name_lookup",
                        otel.name = "session_init.thread_name_lookup",
                    )),
                ))
            } else {
                None
            };
            let setup_config_lock_started = sink.as_ref().map(|_| std::time::Instant::now());
            validate_config_lock_if_configured(&session_configuration).await?;
            export_config_lock_if_configured(&session_configuration, init.thread_id).await?;
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_config_lock_started)
            {
                timings.setup_config_lock = Some(started.elapsed());
            }
            let setup_session_state_started = sink.as_ref().map(|_| std::time::Instant::now());
            let mut state = SessionState::new(session_configuration.clone());
            state.set_thread_skills(initial_thread_skills(&initial_history));
            let managed_network_requirements_configured = config
                .config_layer_stack
                .requirements_toml()
                .network
                .is_some();
            let managed_network_requirements_enabled = config.managed_network_requirements_enabled();
            let network_approval = approval_service.create_session_network_approval();
            let network_policy_decider_session = if managed_network_requirements_configured {
                config.permissions.network.as_ref().map(|_| {
                    Arc::new(RwLock::new(None::<std::sync::Weak<dyn ApprovalSessionCapability>>))
                })
            } else {
                None
            };
            let blocked_request_observer = if managed_network_requirements_configured {
                config
                    .permissions
                    .network
                    .as_ref()
                    .map(|_| Arc::clone(&network_approval).build_blocked_request_observer())
            } else {
                None
            };
            let network_policy_decider =
                network_policy_decider_session
                    .as_ref()
                    .map(|network_policy_decider_session| {
                        Arc::clone(&network_approval).build_network_policy_decider(Arc::clone(
                            network_policy_decider_session,
                        ))
                    });
            let (network_proxy, session_network_proxy) =
                if let Some(spec) = config.permissions.network.as_ref() {
                    let setup_network_proxy_started =
                        sink.as_ref().map(|_| std::time::Instant::now());
                    let current_exec_policy = exec_policy.current();
                    let (network_proxy, session_network_proxy) = Self::start_managed_network_proxy(
                        spec,
                        network_proxy_runtime_factory.as_ref(),
                        current_exec_policy.as_ref(),
                        config.permissions.permission_profile(),
                        network_policy_decider.as_ref().map(Arc::clone),
                        blocked_request_observer.as_ref().map(Arc::clone),
                        managed_network_requirements_configured,
                        network_proxy_audit_metadata,
                    )
                    .instrument(info_span!(
                        "session_init.network_proxy",
                        otel.name = "session_init.network_proxy",
                        session_init.managed_network_requirements_enabled =
                            managed_network_requirements_enabled,
                    ))
                    .await?;
                    if let (Some(timings), Some(started)) =
                        (sink.as_deref_mut(), setup_network_proxy_started)
                    {
                        timings.setup_network_proxy = Some(started.elapsed());
                    }
                    (Some(network_proxy), Some(session_network_proxy))
                } else {
                    (None, None)
                };
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_session_state_started)
            {
                timings.setup_session_state = Some(started.elapsed());
            }

            let setup_hooks_started = sink.as_ref().map(|_| std::time::Instant::now());
            let hooks = build_hooks_for_config(
                &config,
                &default_shell,
                hook_runtime_factory.as_ref(),
            )
            .await;
            if let (Some(timings), Some(started)) = (sink.as_deref_mut(), setup_hooks_started) {
                timings.setup_hooks = Some(started.elapsed());
            }
            for warning in hooks.startup_warnings() {
                post_session_configured_events.push(Event {
                    id: INITIAL_SUBMIT_ID.to_owned(),
                    msg: EventMsg::Warning(WarningEvent {
                        message: warning.clone(),
                    }),
                });
            }

            let analytics_events_client =
                analytics_events_client.unwrap_or_else(AnalyticsEventsClient::disabled);
            let session_id = if session_configuration.session_source.is_non_root_agent() {
                agent_control.session_id()
            } else {
                SessionId::from(init.thread_id)
            };
            let setup_model_client_started = sink.as_ref().map(|_| std::time::Instant::now());
            let model_client_api = model_service
                .create_client(CreateModelClientRequest {
                    selection: ModelSelectionPolicy {
                        requested_model: Some(
                            session_configuration
                                .collaboration_mode
                                .model()
                                .to_string(),
                        ),
                        provider_hint: Some(config.model_provider_id.clone()),
                        allow_default_fallback: true,
                        refresh: ModelCatalogRefresh::OnlineIfUncached,
                    },
                    image_provider: config.image_provider_id.clone(),
                    image_provider_info: config.image_provider.clone(),
                    installation_id: installation_id.clone(),
                    session_id,
                    thread_id: init.thread_id,
                    session_source: session_configuration.session_source.clone(),
                    reasoning_effort: session_configuration
                        .collaboration_mode
                        .reasoning_effort(),
                    service_tier: crate::session::turn::model_service_tier(
                        session_configuration.service_tier.as_deref(),
                    ),
                    verbosity: config.model_verbosity,
                    chat_completions_max_tokens_by_model: config
                        .model_options
                        .iter()
                        .filter_map(|model_option| {
                            model_option
                                .max_tokens
                                .map(|max_tokens| (model_option.model.clone(), max_tokens))
                        })
                        .collect(),
                    enable_request_compression: config
                        .features
                        .enabled(Feature::EnableRequestCompression),
                    include_timing_metrics: config.features.enabled(Feature::RuntimeMetrics),
                    beta_features_header: Self::build_model_client_beta_features_header(
                        config.as_ref(),
                    ),
                })
                .await
                .map_err(|err| anyhow::anyhow!("failed to create model client api: {err}"))?;
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_model_client_started)
            {
                timings.setup_model_client = Some(started.elapsed());
            }
            let setup_services_started = sink.as_ref().map(|_| std::time::Instant::now());
            let agent_control = agent_control.with_session_id(session_id);
            let command_service_state = Arc::new(command_service::CommandSessionState::new(
                config.background_terminal_max_timeout,
            ));
            let session_extension_data =
                extension_api::ExtensionData::new(session_id.to_string());
            session_extension_data.insert(command_service_state.manager_handle());
            let thread_extension_data =
                extension_api::ExtensionData::new(init.thread_id.to_string());
            for contributor in extensions.thread_lifecycle_contributors() {
                contributor.on_thread_start(extension_api::ThreadStartInput {
                    config: config.as_ref(),
                    session_store: &session_extension_data,
                    thread_store: &thread_extension_data,
                });
            }

            let services = SessionServices {
                mcp_connection_manager: Arc::new(RwLock::new(
                    mcp_connection_runtime_factory.uninitialized(
                        &config.permissions.approval_policy,
                        config.permissions.permission_profile().clone(),
                    ),
                )),
                mcp_service,
                mcp_auth_runtime,
                mcp_connection_runtime_factory,
                network_proxy_runtime_factory,
                mcp_startup_cancellation_token: Mutex::new(CancellationToken::new()),
                command_service_state,
                command_service_api,
                shell_zsh_path: config.zsh_path.clone(),
                main_execve_wrapper_exe: config.main_execve_wrapper_exe.clone(),
                analytics_events_client,
                hooks: std::sync::RwLock::new(hooks),
                hook_runtime_factory,
                rollout_thread_trace,
                user_shell: Arc::new(default_shell),
                shell_snapshot_tx,
                show_raw_agent_reasoning: config.show_raw_agent_reasoning,
                exec_policy,
                exec_policy_loader,
                auth_runtime: Arc::clone(&shared_auth_runtime),
                provider_auth_manager: provider_auth_manager.clone(),
                model_transport_state,
                model_provider_factory: Arc::clone(&model_provider_factory),
                api_runtime_factory: Arc::clone(&api_runtime_factory),
                session_telemetry_factory: Arc::clone(&session_telemetry_factory),
                memory_tool_developer_instructions_provider,
                model_service,
                sandbox_runtime,
                session_telemetry,
                tool_approvals: Mutex::new(ApprovalStore::default()),
                guardian_rejections: Mutex::new(HashMap::new()),
                guardian_rejection_circuit_breaker: Mutex::new(Default::default()),
                runtime_handle: tokio::runtime::Handle::current(),
                skill_service,
                extensions,
                session_extension_data,
                thread_extension_data,
                agent_control,
                network_proxy,
                network_approval: Arc::clone(&network_approval),
                state_db: state_db_ctx.clone(),
                live_thread: live_thread_init.as_ref().cloned(),
                thread_store: Arc::clone(&thread_store),
                live_thread_factory,
                attestation_provider: attestation_provider.clone(),
                active_event_subscriptions,
                model_client_api,
                openai_file_uploader,
                code_mode_service,
                code_mode_runtime_factory,
                approval_service,
                goal_service,
                tool_service,
                environment_manager,
            };
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_services_started)
            {
                timings.setup_services = Some(started.elapsed());
            }
            services
                .model_client_api
                .set_window_generation(init.window_generation);
            let (out_of_band_elicitation_paused, _out_of_band_elicitation_paused_rx) =
                watch::channel(false);

            let (mailbox, mailbox_rx) = Mailbox::new();
            // The display clone drops each `TurnContext` payload, so capture the
            // prepared ids that already own a full durable record before the
            // clone discards them. Rollback and live appends keep this index in
            // sync afterwards.
            let mut durable_full_prepared_ids = std::collections::HashSet::new();
            let setup_display_history_started = sink.as_ref().map(|_| std::time::Instant::now());
            let display_rollout_items = match initial_history {
                InitialHistory::Resumed(history) => {
                    // The display projection clones the whole resumed rollout
                    // (and drops each TurnContext's ~1MB snapshot payload). That
                    // is synchronous CPU work on a potentially huge history, so
                    // running it on the async worker starves the concurrently
                    // spawned stored-head read: the queue delay it reports ends
                    // up tracking this clone's duration. Move the owned history
                    // into the blocking pool, compute there, and hand it back so
                    // the downstream resume path keeps reading the same data
                    // (no second deep copy).
                    let projected = build_resumed_display_projection_blocking(history).await;
                    durable_full_prepared_ids = projected.durable_full_prepared_ids;
                    initial_history = InitialHistory::Resumed(projected.history);
                    projected.display_rollout_items
                }
                history => {
                    let mut items = match live_thread_init.as_ref() {
                        Some(live_thread) => live_thread
                            .load_history(/*include_archived*/ false)
                            .await
                            .map(|history| history.items)
                            .unwrap_or_default(),
                        None => Vec::new(),
                    };
                    if let InitialHistory::Forked(forked_items) = &history {
                        items.extend(forked_items.iter().cloned());
                    }
                    initial_history = history;
                    items
                }
            };
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_display_history_started)
            {
                timings.setup_display_history = Some(started.elapsed());
            }
            let now = Utc::now().timestamp();
            // Spawn -> await start: the window the concurrent setup legs run in.
            let await_start = sink.as_ref().map(|_| std::time::Instant::now());
            let stored_thread_head = match stored_thread_head_task {
                Some(task) => task.await.ok().flatten(),
                None => None,
            };
            if let (Some(timings), Some(started)) = (sink.as_deref_mut(), await_start) {
                timings.setup_stored_head = Some(started.elapsed());
            }
            // The split is sent from the task body just before it returns, so it
            // is already buffered by the time `task.await` above completes.
            if let (Some(timings), Some(split_rx)) =
                (sink.as_deref_mut(), stored_head_split_rx)
                && let (Some(spawned_at), Some(await_start)) =
                    (stored_head_spawned_at, await_start)
                && let Ok((body_begin, body_end)) = split_rx.await
            {
                let (queue, body, leg_gap) =
                    stored_head_split(spawned_at, body_begin, body_end, await_start);
                timings.setup_stored_head_queue = Some(queue);
                timings.setup_stored_head_body = Some(body);
                timings.setup_stored_head_leg_gap = Some(leg_gap);
            }
            let setup_presentation_started = sink.as_ref().map(|_| std::time::Instant::now());
            let thread_name = stored_thread_head
                .as_ref()
                .and_then(thread_title_from_stored_thread);
            session_configuration.thread_name = thread_name.clone();
            // `SessionState` was built from an earlier clone of
            // `session_configuration`; mirror the title into it exactly as the
            // previous serial ordering did.
            state.session_configuration.thread_name = thread_name.clone();
            // A stored presentation only exists when a live thread is being
            // initialized. Without a live thread the shared head read still
            // supplies the title, but presentation facts must keep coming from
            // the rollout items as before.
            let stored_presentation = live_thread_init
                .as_ref()
                .and(stored_thread_head.as_ref())
                .map(|stored_thread| {
                    crate::live_thread_presentation::presentation_from_stored_thread(stored_thread)
                });
            let has_stored_presentation = stored_presentation.is_some();
            let mut display_presentation = match stored_presentation {
                Some(presentation) => presentation,
                None => {
                    let mut presentation = thread_service_api::LiveThreadPresentationSnapshot {
                        forked_from_id: init.forked_from_id,
                        preview: String::new(),
                        name: thread_name,
                        created_at: 0,
                        updated_at: now,
                        cli_version: String::new(),
                        git_info: None,
                        skills: state.thread_skills(),
                    };
                    crate::live_thread_presentation::hydrate_presentation_from_rollout_items(
                        &mut presentation,
                        &display_rollout_items,
                    );
                    if presentation.created_at == 0 {
                        presentation.created_at = now;
                    }
                    if presentation.cli_version.is_empty() {
                        presentation.cli_version = env!("CARGO_PKG_VERSION").to_string();
                    }
                    presentation
                }
            };
            if !has_stored_presentation || matches!(&initial_history, InitialHistory::Forked(_)) {
                crate::live_thread_presentation::replace_live_fields_from_rollout_items(
                    &mut display_presentation,
                    &display_rollout_items,
                );
            }
            state.set_thread_skills(display_presentation.skills.clone());
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_presentation_started)
            {
                timings.setup_presentation = Some(started.elapsed());
            }
            let setup_session_construct_started = sink.as_ref().map(|_| std::time::Instant::now());
            let sess = Arc::new(Session {
                self_weak: OnceLock::new(),
                conversation_id: init.thread_id,
                installation_id,
                tx_event: tx_event.clone(),
                agent_status,
                out_of_band_elicitation_paused,
                state: Mutex::new(state),
                cache_usage: Arc::new(std::sync::Mutex::new(
                    crate::cache_usage::CacheUsageState::from_rollout(
                        init.thread_id.to_string(), &display_rollout_items,
                    ),
                )),
                cache_usage_write: Mutex::new(()),
                settings_update_lock: Mutex::new(()),
                managed_network_proxy_refresh_lock: Semaphore::new(/*permits*/ 1),
                features: config.features.clone(),
                pending_mcp_server_refresh_config: Mutex::new(None),
                active_turn: Mutex::new(None),
                preferred_terminal_size: std::sync::Mutex::new(None),
                mailbox,
                mailbox_rx: Mutex::new(mailbox_rx),
                idle_pending_input: Mutex::new(Vec::new()),
                last_system_error_message: Mutex::new(None),
                model_observed_display_events: Mutex::new(HashMap::new()),
                code_mode_output_budget: Arc::new(tokio::sync::Semaphore::new(8)),
                code_mode_output_error: Mutex::new(None),
                code_mode_output_wake: Mutex::new(None),
                code_mode_output_wake_cancellation: tokio_util::sync::CancellationToken::new(),
                mcp_idle_scan_handle: Mutex::new(None),
                mcp_idle_release_policy: Mutex::new(None),
                code_mode_output_commit: Mutex::new(Default::default()),
                display_rollout_items: Mutex::new(if matches!(&initial_history, InitialHistory::Resumed(_)) {
                    let mut display = crate::session::display_history::DisplayRolloutItems::from_resumed(display_rollout_items);
                    display.seed_durable_full_prepared(durable_full_prepared_ids);
                    display
                } else {
                    display_rollout_items.into()
                }),
                prepared_prefix_fold_cache: Mutex::new(None),
                #[cfg(test)]
                prepared_prefix_fold_count: std::sync::atomic::AtomicUsize::new(0),
                display_presentation: Mutex::new(display_presentation),
                native_submissions_in_handoff: Arc::default(),
                scheduler: Mutex::new(()),
                code_mode_continuations: Mutex::new(Default::default()),
                code_mode_shutdown_tasks: Mutex::new(Vec::new()),
                #[cfg(test)]
                force_wait_command_for_tests: AtomicBool::new(false),
                #[cfg(test)]
                goal_continuation_before_launch_hook: Mutex::new(None),
                #[cfg(test)]
                unlocked_turn_build_hook: Mutex::new(None),
                #[cfg(test)]
                start_task_after_lock_hook: Mutex::new(None),
                #[cfg(test)]
                mcp_policy_sync_count: std::sync::atomic::AtomicUsize::new(0),
                #[cfg(test)]
                rollout_materialize_count: std::sync::atomic::AtomicUsize::new(0),
                goal_runtime: GoalRuntimeState::new(),
                guardian_review_session: GuardianReviewSessionManager::default(),
                services,
                next_internal_sub_id: AtomicU64::new(0),
                thread_wait: ThreadWaitState::default(),
                skill_cache_config_version: std::sync::Mutex::new(None),
            });
            let _ = sess.self_weak.set(Arc::downgrade(&sess));
            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), setup_session_construct_started)
            {
                timings.setup_session_construct = Some(started.elapsed());
            }
            if let Some(network_policy_decider_session) = network_policy_decider_session {
                let mut guard = network_policy_decider_session.write().await;
                let session_capability: Arc<dyn ApprovalSessionCapability> = sess.clone();
                *guard = Some(Arc::downgrade(&session_capability));
            }
            let events = std::iter::once(Event {
                id: INITIAL_SUBMIT_ID.to_owned(),
                msg: EventMsg::SessionConfigured(SessionConfiguredEvent {
                    session_id,
                    thread_id: init.thread_id,
                    forked_from_id: init.forked_from_id,
                    thread_source: session_configuration.thread_source,
                    thread_name: session_configuration.thread_name.clone(),
                    model: session_configuration.collaboration_mode.model().to_string(),
                    model_provider_id: config.model_provider_id.clone(),
                    service_tier: session_configuration.service_tier.clone(),
                    approval_policy: session_configuration.approval_policy.value(),
                    approvals_reviewer: session_configuration.approvals_reviewer,
                    permission_profile: session_configuration.permission_profile(),
                    active_permission_profile: session_configuration.active_permission_profile(),
                    cwd: session_configuration.cwd.clone(),
                    reasoning_effort: session_configuration.collaboration_mode.reasoning_effort(),
                    // No production consumer reads this field: it is not in the
                    // rollout persistence allowlist, and clients (TUI/frontend)
                    // rebuild history from `thread/read` turns, not from here.
                    // Filling it would be an O(N) clone of every `EventMsg` on
                    // the resume critical path for nothing.
                    initial_messages: None,
                    network_proxy: session_network_proxy.filter(|_| {
                        Self::managed_network_proxy_active_for_permission_profile(
                            session_configuration
                                .permission_profile_state()
                                .permission_profile(),
                        )
                    }),
                    rollout_path,
                }),
            })
            .chain(post_session_configured_events.into_iter());
            let setup_events_started = sink.as_ref().map(|_| std::time::Instant::now());
            for event in events {
                sess.send_event_raw(event).await;
            }
            if let (Some(timings), Some(started)) = (sink.as_deref_mut(), setup_events_started) {
                timings.setup_events = Some(started.elapsed());
            }

            if let (Some(timings), Some(started)) =
                (sink.as_deref_mut(), session_setup_started)
            {
                timings.session_setup = Some(started.elapsed());
            }
            let mcp_runtime_started = sink.as_ref().map(|_| std::time::Instant::now());
            start_session_mcp_runtime(
                &sess,
                &config,
                &session_configuration,
                mcp_servers,
                auth_statuses,
                tx_event.clone(),
            )
            .await?;
            if let (Some(timings), Some(started)) = (sink.as_deref_mut(), mcp_runtime_started) {
                timings.mcp_runtime = Some(started.elapsed());
            }
            if startup_prewarm_policy == crate::StartupPrewarmPolicy::Schedule {
                // Claim before spawning so the turn path never schedules a
                // second prewarm for this session.
                let _ = sess.claim_startup_prewarm_scheduled().await;
                sess.schedule_startup_prewarm(session_configuration.base_instructions.clone())
                    .await;
            }
            let session_start_source = match &initial_history {
                InitialHistory::Resumed(_) => hooks_api::SessionStartSource::Resume,
                InitialHistory::New | InitialHistory::Forked(_) => {
                    hooks_api::SessionStartSource::Startup
                }
                InitialHistory::Cleared => hooks_api::SessionStartSource::Clear,
            };

            Box::pin(sess.record_initial_history_timed(
                initial_history,
                sink.as_deref_mut(),
            ))
            .await?;
            {
                let mut state = sess.state.lock().await;
                state.set_pending_session_start_source(Some(session_start_source));
            }

            Ok(sess)
        })
        .await;
        if let (Some(timings), Some(started)) = (sink, serial_tail_started) {
            timings.serial_tail = Some(started.elapsed());
        }
        match session_result {
            Ok(sess) => {
                live_thread_init.commit();
                Ok(sess)
            }
            Err(err) => {
                live_thread_init.discard().await;
                Err(err)
            }
        }
    }
}

/// Result of projecting a resumed rollout for the display store off the async
/// worker.
struct ResumedDisplayProjection {
    /// The original resumed history, handed back so the resume path keeps
    /// reading the full durable rollout (no second deep copy).
    history: protocol::protocol::ResumedHistory,
    /// Slimmed display items, byte-for-byte what
    /// `clone_resumed_display_items` produced on the async worker before.
    display_rollout_items: Vec<RolloutItem>,
    /// Prepared ids that durably own a full section payload.
    durable_full_prepared_ids: std::collections::HashSet<String>,
    /// The thread the projection actually ran on, captured so tests can prove
    /// it is off the async worker.
    #[cfg(test)]
    executed_on: std::thread::ThreadId,
}

/// Build the resumed display projection on the blocking pool.
///
/// The display clone is synchronous CPU work over the whole rollout (it drops
/// each TurnContext's ~1MB snapshot payload), so running it on the async worker
/// starves the concurrently spawned stored-head read. Moving the owned history
/// into `spawn_blocking` keeps that CPU off the async worker while reusing the
/// same data, and hands the untouched history back for the resume path.
///
/// A panic in the projection is propagated via `resume_unwind` so it surfaces
/// exactly like the previous inline clone did, rather than being silently
/// dropped by a `JoinError`.
async fn build_resumed_display_projection_blocking(
    history: protocol::protocol::ResumedHistory,
) -> ResumedDisplayProjection {
    let join = tokio::task::spawn_blocking(move || {
        let durable_full_prepared_ids =
            crate::session::display_history::durable_full_prepared_ids(&history.history);
        let display_rollout_items =
            crate::session::display_history::clone_resumed_display_items(&history.history);
        ResumedDisplayProjection {
            history,
            display_rollout_items,
            durable_full_prepared_ids,
            #[cfg(test)]
            executed_on: std::thread::current().id(),
        }
    });
    match join.await {
        Ok(projection) => projection,
        Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
        Err(err) => {
            // `spawn_blocking` only fails by panic or cancellation; a cancelled
            // projection cannot be reconstructed, so surface it as a panic-like
            // abort instead of inventing an empty display.
            panic!("resumed display projection task was cancelled: {err}");
        }
    }
}

/// Stable label for the `InitialHistory` arm, so log rows can be grouped by
/// NEW vs RESUME without a post-hoc join against `state_5`.
fn initial_history_kind(history: &InitialHistory) -> &'static str {
    match history {
        InitialHistory::New => "new",
        InitialHistory::Cleared => "cleared",
        InitialHistory::Resumed(_) => "resume",
        InitialHistory::Forked(_) => "forked",
    }
}

fn emit_feature_metrics(
    features: &features::Features,
    metrics: &dyn session_telemetry_api::SessionTelemetry,
) {
    for feature in FEATURES {
        if matches!(feature.stage, features::Stage::Removed) {
            continue;
        }
        if features.enabled(feature.id) != feature.default_enabled {
            metrics.counter(
                "codex.feature.state",
                /*inc*/ 1,
                &[
                    ("feature", feature.key),
                    ("value", &features.enabled(feature.id).to_string()),
                ],
            );
        }
    }
}

#[cfg(test)]
mod resumed_display_projection_tests {
    use super::*;

    fn resumed_history(count: usize) -> protocol::protocol::ResumedHistory {
        protocol::protocol::ResumedHistory {
            conversation_id: ThreadId::new(),
            history: (0..count)
                .map(|num_turns| {
                    RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadRolledBack(
                        protocol::protocol::ThreadRolledBackEvent {
                            num_turns: num_turns as u32,
                        },
                    ))
                })
                .collect(),
            rollout_path: None,
        }
    }

    /// A `TurnContext` whose `init_context_snapshot` carries a non-empty
    /// `prepared_display_item.sections` payload, so the display clone must take
    /// the slim branch (drop the payload) rather than a verbatim `item.clone()`.
    fn turn_context_with_payload() -> RolloutItem {
        let section = protocol::items::InjectedContextSection {
            id: Some("canonical:0".to_string()),
            kind: "tools".to_string(),
            channel: Some("developer".to_string()),
            placement: Some("initialContext".to_string()),
            order: Some(0),
            label: "Tools".to_string(),
            text: "schema ".repeat(2048),
            structured: None,
        };
        let prepared = protocol::items::InjectedContextItem {
            id: "canonical".to_string(),
            kind: Some(protocol::items::InjectedContextKind::Initialization),
            injection_reason: Some("initialization".to_string()),
            title: "Initialization".to_string(),
            preview: "Tools".to_string(),
            sections: vec![section],
        };
        RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some("turn-with-payload".to_string()),
            trace_id: None,
            cwd: std::path::PathBuf::from("/"),
            current_date: None,
            timezone: None,
            approval_policy: protocol::protocol::AskForApproval::OnRequest,
            sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: crate::ReasoningSummaryConfig::default(),
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: vec!["developer payload".repeat(512)],
                contextual_user_sections: vec!["contextual payload".repeat(512)],
                assembly: Some(protocol::protocol::InjectedContextEnvelope {
                    id: prepared.id.clone(),
                    injection_reason: prepared.injection_reason.clone(),
                    sections: prepared.sections.clone(),
                }),
                prepared_display_item: Some(prepared),
            }),
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    #[test]
    fn resumed_display_projection_matches_inline_reference() {
        let history = resumed_history(64);
        let expected_ids =
            crate::session::display_history::durable_full_prepared_ids(&history.history);
        let expected_items =
            crate::session::display_history::clone_resumed_display_items(&history.history);
        let expected_history = history.history.clone();

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime should build");
        let (projection, returned_history) = runtime.block_on(async move {
            let projection = build_resumed_display_projection_blocking(history).await;
            let returned_history = projection.history.history.clone();
            (projection, returned_history)
        });

        assert_eq!(
            serde_json::to_value(&projection.display_rollout_items).unwrap(),
            serde_json::to_value(&expected_items).unwrap(),
            "offloaded projection must match the inline clone item-for-item"
        );
        assert_eq!(
            projection.durable_full_prepared_ids, expected_ids,
            "offloaded projection must match the inline durable-id scan"
        );
        assert_eq!(
            serde_json::to_value(&returned_history).unwrap(),
            serde_json::to_value(&expected_history).unwrap(),
            "the untouched resumed history must be handed back unchanged"
        );
    }

    /// Proves the resumed display projection runs off the async worker: the
    /// blocking-pool thread that executes it must differ from the worker thread
    /// that drives the session-init future. This is the deterministic form of
    /// "the projection no longer starves the concurrently spawned stored-head
    /// read": if the clone ran inline, both thread ids would be identical.
    #[test]
    fn resumed_display_projection_runs_off_the_async_worker() {
        let history = resumed_history(200_000);
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime should build");
        let (async_worker_thread, projection_thread) = runtime.block_on(async move {
            let async_worker_thread = std::thread::current().id();
            let projection = build_resumed_display_projection_blocking(history).await;
            (async_worker_thread, projection.executed_on)
        });
        assert_ne!(
            async_worker_thread, projection_thread,
            "the resumed display projection must run off the async worker"
        );
    }

    /// The offloaded projection must take the `TurnContext` slim branch: the
    /// display items drop the section payload, while the history handed back to
    /// the resume path keeps the full payload untouched.
    #[test]
    fn resumed_display_projection_slims_turn_context_payload_but_keeps_history() {
        let mut history = resumed_history(3);
        history.history.push(turn_context_with_payload());
        let durable_ids_before =
            crate::session::display_history::durable_full_prepared_ids(&history.history);
        assert!(
            durable_ids_before.contains("canonical"),
            "fixture must own a full prepared payload before projection"
        );

        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("test runtime should build");
        let projection = runtime.block_on(build_resumed_display_projection_blocking(history));

        // The slim display copy drops the payload on the projected TurnContext.
        let slim_context = projection
            .display_rollout_items
            .iter()
            .find_map(|item| match item {
                RolloutItem::TurnContext(context)
                    if context.turn_id.as_deref() == Some("turn-with-payload") =>
                {
                    Some(context)
                }
                _ => None,
            })
            .expect("slim TurnContext must be projected");
        let slim_snapshot = slim_context
            .init_context_snapshot
            .as_ref()
            .expect("slim snapshot must remain");
        assert!(
            slim_snapshot.developer_sections.is_empty(),
            "display copy must drop developer sections"
        );
        let slim_prepared = slim_snapshot
            .prepared_display_item
            .as_ref()
            .expect("prepared identity must survive");
        assert_eq!(slim_prepared.id, "canonical");
        assert!(
            slim_prepared.sections.is_empty(),
            "display copy must drop the prepared section payload"
        );

        // The history handed back to the resume path keeps the full payload.
        let kept_context = projection
            .history
            .history
            .iter()
            .find_map(|item| match item {
                RolloutItem::TurnContext(context)
                    if context.turn_id.as_deref() == Some("turn-with-payload") =>
                {
                    Some(context)
                }
                _ => None,
            })
            .expect("resumed history must keep its TurnContext");
        let kept_prepared = kept_context
            .init_context_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.prepared_display_item.as_ref())
            .expect("resumed history must keep the prepared item");
        assert_eq!(
            kept_prepared.sections.len(),
            1,
            "resume path must still read the full durable payload (no second deep copy)"
        );
        assert_eq!(
            projection.durable_full_prepared_ids, durable_ids_before,
            "durable ids are captured before the clone drops the payload"
        );
    }
}
