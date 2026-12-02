use super::*;

pub(super) struct SessionInitBasics {
    pub(super) forked_from_id: Option<ThreadId>,
    pub(super) thread_id: ThreadId,
    pub(super) window_generation: u64,
    pub(super) event_persistence_mode: ThreadEventPersistenceMode,
}

/// Whether session init must read the stored thread head (title + stored
/// presentation) from the thread store.
///
/// Only a resumed thread can already have a stored head. `New`, `Cleared`, and
/// `Forked` all allocate a fresh thread id whose rollout is not materialized
/// until `record_initial_history` runs, so a read would always come back empty
/// while still paying for a rollout file search on a large install.
pub(super) fn needs_stored_thread_head(initial_history: &InitialHistory) -> bool {
    matches!(initial_history, InitialHistory::Resumed(_))
}

/// The three measured spans of the background stored-head read.
///
/// `queue` is the delay from spawning the task to the task body actually
/// starting, `body` is the body's own duration, and `leg_gap` is the delay
/// from spawning to reaching the `task.await` (the window the concurrent setup
/// legs run in). When the read truly overlaps those legs, `queue` is much
/// smaller than `leg_gap`; when `queue` is close to `leg_gap` the task only
/// began when awaited. `setup_stored_head` (the `await` duration) reconciles as
/// `queue + body - leg_gap`, floored at zero.
pub(super) fn stored_head_split(
    spawned_at: std::time::Instant,
    body_begin: std::time::Instant,
    body_end: std::time::Instant,
    await_start: std::time::Instant,
) -> (
    std::time::Duration,
    std::time::Duration,
    std::time::Duration,
) {
    (
        body_begin.saturating_duration_since(spawned_at),
        body_end.saturating_duration_since(body_begin),
        await_start.saturating_duration_since(spawned_at),
    )
}

pub(super) fn derive_session_init_basics(
    initial_history: &InitialHistory,
    persist_extended_history: bool,
) -> SessionInitBasics {
    let event_persistence_mode = if persist_extended_history {
        ThreadEventPersistenceMode::Extended
    } else {
        ThreadEventPersistenceMode::Limited
    };
    let thread_id = match initial_history {
        InitialHistory::New | InitialHistory::Cleared | InitialHistory::Forked(_) => {
            ThreadId::default()
        }
        InitialHistory::Resumed(resumed_history) => resumed_history.conversation_id,
    };
    let window_generation = match initial_history {
        InitialHistory::Resumed(resumed_history) => u64::try_from(
            resumed_history
                .history
                .iter()
                .filter(|item| matches!(item, RolloutItem::Compacted(_)))
                .count(),
        )
        .unwrap_or(u64::MAX),
        InitialHistory::New | InitialHistory::Cleared | InitialHistory::Forked(_) => 0,
    };

    SessionInitBasics {
        forked_from_id: initial_history.forked_from_id(),
        thread_id,
        window_generation,
        event_persistence_mode,
    }
}

pub(super) async fn load_auth_and_mcp(
    shared_auth_runtime: SharedAuthRuntime,
    config: Arc<Config>,
    mcp_service: Arc<dyn McpServiceApi>,
    plugins_manager: SharedPluginRuntime,
    mcp_auth_runtime: Arc<dyn McpAuthRuntime>,
) -> (
    Option<RequestAuthSnapshot>,
    HashMap<String, EffectiveMcpServer>,
    HashMap<String, McpAuthStatusEntry>,
    crate::session::codex_runtime::SessionInitTimings,
) {
    // Gated by the cheap-timings marker so a normal install never reads the
    // clock. `None` means "not measured" and is skipped when emitting.
    let enabled = model_service::performance_timings_enabled();
    let total_started = enabled.then(std::time::Instant::now);
    let lap = enabled.then(std::time::Instant::now);
    let mut timings = crate::session::codex_runtime::SessionInitTimings::default();

    let auth_snapshot = shared_auth_runtime.auth().await;
    if let Some(started) = lap {
        timings.auth_snapshot = Some(started.elapsed());
    }
    let lap = enabled.then(std::time::Instant::now);
    let auth_context = mcp_service.codex_apps_auth_context(auth_snapshot.as_ref());
    let mcp_servers = mcp_service
        .effective_servers(plugins_manager.as_ref(), &config, auth_context.as_ref())
        .await;
    if let Some(started) = lap {
        timings.effective_servers = Some(started.elapsed());
    }
    let host_owned_codex_apps_enabled = config.features.apps_enabled_for_auth(
        auth_snapshot
            .as_ref()
            .is_some_and(auth_types::RequestAuthSnapshot::uses_codex_backend),
    );
    let lap = enabled.then(std::time::Instant::now);
    let auth_statuses = mcp_auth_runtime
        .compute_auth_statuses(
            mcp_servers
                .iter()
                .map(|(name, server)| (name.clone(), server.clone()))
                .collect(),
            config.mcp_oauth_credentials_store_mode,
            host_owned_codex_apps_enabled,
        )
        .await;
    if let Some(started) = lap {
        timings.compute_auth_statuses = Some(started.elapsed());
    }
    timings.auth_mcp = total_started.map(|started| started.elapsed());
    (auth_snapshot, mcp_servers, auth_statuses, timings)
}

pub(super) fn build_post_session_configured_events(config: &Config) -> Vec<Event> {
    let mut events = Vec::new();

    for usage in config.features.legacy_feature_usages() {
        events.push(Event {
            id: INITIAL_SUBMIT_ID.to_owned(),
            msg: EventMsg::DeprecationNotice(DeprecationNoticeEvent {
                summary: usage.summary.clone(),
                details: usage.details.clone(),
            }),
        });
    }
    for message in &config.startup_warnings {
        events.push(Event {
            id: "".to_owned(),
            msg: EventMsg::Warning(WarningEvent {
                message: message.clone(),
            }),
        });
    }
    let config_path = config.codex_home.join(CONFIG_TOML_FILE);
    if let Some(event) = unstable_features_warning_event(
        config
            .config_layer_stack
            .effective_config()
            .get("features")
            .and_then(TomlValue::as_table),
        config.suppress_unstable_features_warning,
        &config.features,
        &config_path.display().to_string(),
    ) {
        events.push(event);
    }
    if config.permissions.approval_policy.value() == AskForApproval::OnFailure {
        events.push(Event {
            id: "".to_owned(),
            msg: EventMsg::Warning(WarningEvent {
                message: "`on-failure` approval policy is deprecated and will be removed in a future release. Use `on-request` for interactive approvals or `never` for non-interactive runs.".to_string(),
            }),
        });
    }

    events
}

struct SessionMcpStartupPlan {
    required_mcp_servers: Vec<String>,
    enabled_mcp_server_count: usize,
    required_mcp_server_count: usize,
    host_owned_codex_apps_enabled: bool,
    client_elicitation_support: McpClientElicitationSupport,
}

fn derive_session_mcp_startup_plan(
    features: &ManagedFeatures,
    auth_snapshot: Option<&RequestAuthSnapshot>,
    mcp_servers: &HashMap<String, EffectiveMcpServer>,
) -> SessionMcpStartupPlan {
    let mut required_mcp_servers: Vec<String> = mcp_servers
        .iter()
        .filter(|(_, server)| server.enabled() && server.required())
        .map(|(name, _)| name.clone())
        .collect();
    required_mcp_servers.sort();
    let enabled_mcp_server_count = mcp_servers
        .values()
        .filter(|server| server.enabled())
        .count();
    let required_mcp_server_count = required_mcp_servers.len();
    let host_owned_codex_apps_enabled = features.apps_enabled_for_auth(
        auth_snapshot.is_some_and(auth_types::RequestAuthSnapshot::uses_codex_backend),
    );
    let client_elicitation_support = McpClientElicitationSupport::from_auth_elicitation_enabled(
        features.enabled(Feature::AuthElicitation),
    );

    SessionMcpStartupPlan {
        required_mcp_servers,
        enabled_mcp_server_count,
        required_mcp_server_count,
        host_owned_codex_apps_enabled,
        client_elicitation_support,
    }
}

#[allow(clippy::await_holding_invalid_type)]
pub(super) async fn start_session_mcp_runtime(
    sess: &Arc<Session>,
    config: &Arc<Config>,
    session_configuration: &SessionConfiguration,
    auth_snapshot: Option<RequestAuthSnapshot>,
    mcp_servers: HashMap<String, EffectiveMcpServer>,
    auth_statuses: HashMap<String, McpAuthStatusEntry>,
    tx_event: Sender<Event>,
) -> anyhow::Result<()> {
    let startup_plan =
        derive_session_mcp_startup_plan(&config.features, auth_snapshot.as_ref(), &mcp_servers);
    let tool_plugin_provenance = sess
        .services
        .mcp_service
        .tool_plugin_provenance(sess.services.plugins_manager.as_ref(), config.as_ref())
        .await;
    let codex_apps_auth_context = sess
        .services
        .mcp_service
        .codex_apps_auth_context(auth_snapshot.as_ref());
    {
        let mut cancel_guard = sess.services.mcp_startup_cancellation_token.lock().await;
        cancel_guard.cancel();
        *cancel_guard = CancellationToken::new();
    }
    let turn_environment = crate::environment_selection::resolve_environment_selections(
        sess.services.environment_manager.as_ref(),
        &session_configuration.environments,
    )
    .map_err(|err| {
        ProtocolErr::InvalidRequest(err.to_string().replace(
            "unknown turn environment id",
            "unknown stored MCP environment id",
        ))
    })?
    .primary()
    .cloned();
    let local_environment = sess.services.environment_manager.local_environment();
    let mcp_runtime_environment = match turn_environment {
        Some(turn_environment) => sess.services.mcp_service.build_runtime_environment(
            Arc::clone(&turn_environment.environment),
            Arc::clone(&local_environment),
            turn_environment.cwd.to_path_buf(),
        ),
        None => {
            let environment = sess
                .services
                .environment_manager
                .default_environment()
                .unwrap_or_else(|| Arc::clone(&local_environment));
            sess.services.mcp_service.build_runtime_environment(
                environment,
                local_environment,
                session_configuration.cwd.to_path_buf(),
            )
        }
    };
    let mcp_connection_runtime_start = sess
        .services
        .mcp_service
        .start_connection_runtime(
            sess.services.mcp_connection_runtime_factory.as_ref(),
            mcp_service_api::McpConnectionRuntimeStartRequest {
                mcp_servers,
                thread_id: Some(sess.conversation_id.to_string()),
                store_mode: config.mcp_oauth_credentials_store_mode,
                auth_entries: auth_statuses,
                approval_policy: session_configuration.approval_policy.clone(),
                submit_id: INITIAL_SUBMIT_ID.to_owned(),
                tx_event,
                initial_permission_profile: session_configuration.permission_profile().clone(),
                runtime_environment: mcp_runtime_environment,
                codex_home: config.codex_home.to_path_buf(),
                codex_apps_tools_cache_key: codex_apps_tools_cache_key(
                    codex_apps_auth_context.as_ref(),
                ),
                host_owned_codex_apps_enabled: startup_plan.host_owned_codex_apps_enabled,
                client_elicitation_support: startup_plan.client_elicitation_support,
                tool_plugin_provenance,
                codex_apps_auth_provider: crate::session::session::mcp_session_impl::live_codex_apps_auth_provider(
                    sess.services.mcp_service.as_ref(),
                    Some(&sess.services.auth_runtime),
                    auth_snapshot.as_ref(),
                ),
                elicitation_reviewer: Some(sess.mcp_elicitation_reviewer()),
                mcp_input_sink: Some(sess.mcp_input_sink()),
            },
        )
        .instrument(info_span!(
            "session_init.mcp_manager_init",
            otel.name = "session_init.mcp_manager_init",
            session_init.enabled_mcp_server_count = startup_plan.enabled_mcp_server_count,
            session_init.required_mcp_server_count = startup_plan.required_mcp_server_count,
        ))
        .await;
    let mcp_connection_manager = mcp_connection_runtime_start.runtime;
    let cancel_token = mcp_connection_runtime_start.startup_cancellation_token;
    // A session normally starts its MCP runtime once. If a future path starts it
    // again on the same session, the previous manager must be shut down rather
    // than dropped: `McpConnectionManager`'s `Drop` only clears its client map,
    // so a bare overwrite would orphan live MCP child processes (they would keep
    // running with no owner and no shutdown). Replace under the write lock, then
    // shut the old manager down outside it so the lock is never held across an
    // `.await`.
    let mut previous_manager = {
        let mut manager_guard = sess.services.mcp_connection_manager.write().await;
        std::mem::replace(&mut *manager_guard, mcp_connection_manager)
    };
    if previous_manager.has_servers() {
        previous_manager
            .shutdown(mcp_service::McpChildShutdownReason::ConfigRefresh)
            .await;
    }
    {
        let mut cancel_guard = sess.services.mcp_startup_cancellation_token.lock().await;
        if cancel_guard.is_cancelled() {
            cancel_token.cancel();
        }
        *cancel_guard = cancel_token;
    }
    if !startup_plan.required_mcp_servers.is_empty() {
        let failures = sess
            .services
            .mcp_connection_manager
            .read()
            .await
            .required_startup_failures(&startup_plan.required_mcp_servers)
            .instrument(info_span!(
                "session_init.required_mcp_wait",
                otel.name = "session_init.required_mcp_wait",
                session_init.required_mcp_server_count = startup_plan.required_mcp_server_count,
            ))
            .await;
        if !failures.is_empty() {
            let details = failures
                .iter()
                .map(|failure| format!("{}: {}", failure.server, failure.error))
                .collect::<Vec<_>>()
                .join("; ");
            anyhow::bail!("required MCP servers failed to initialize: {details}");
        }
    }

    // Start the idle-release scan unconditionally: it is one cheap sleep loop,
    // and starting it even with no servers (or release disabled) means a later
    // config refresh that adds servers or enables release takes effect without
    // restarting the session.
    sess.start_mcp_idle_release_scan(config.as_ref()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use auth_types::AuthMode;
    use auth_types::BearerRequestAuthSnapshot;
    use config_types::McpServerConfig;
    use config_types::McpServerTransportConfig;
    use features::Features;

    /// The split must be self-consistent: the await only pays what is left of
    /// the task, so `queue + body - leg_gap` equals the await duration when the
    /// task is still running at the await (`body_end >= await_start`) — the
    /// common case. This is the invariant the `setup_stored_head` breakdown
    /// relies on.
    #[test]
    fn stored_head_split_reconciles_with_the_await_duration() {
        let spawn = std::time::Instant::now();
        let body_begin = spawn + std::time::Duration::from_millis(5);
        let body_end = body_begin + std::time::Duration::from_millis(6);
        // The task is still running when the await starts, so the await pays
        // the remaining `body_end - await_start`.
        let await_start = body_begin + std::time::Duration::from_millis(3);
        let await_end = body_end;

        let (queue, body, leg_gap) = stored_head_split(spawn, body_begin, body_end, await_start);
        assert_eq!(queue, std::time::Duration::from_millis(5));
        assert_eq!(body, std::time::Duration::from_millis(6));
        assert_eq!(leg_gap, std::time::Duration::from_millis(8));

        let reconciled = queue + body - leg_gap;
        let await_duration = await_end - await_start;
        assert_eq!(
            reconciled, await_duration,
            "queue + body - leg_gap must equal the await duration"
        );
        assert_eq!(
            reconciled,
            std::time::Duration::from_millis(3),
            "await must pay only the remainder of the body"
        );
    }

    /// When the task finishes before the await starts (`body_end < await_start`),
    /// the analytic `queue + body - leg_gap` goes negative and is floored to
    /// zero; the real `setup_stored_head` is also ~0 because the await finds the
    /// task already done. The function returns the raw spans (no floor), so this
    /// test documents the floor boundary rather than asserting a negative value.
    #[test]
    fn stored_head_split_is_negative_when_task_finished_before_await() {
        let spawn = std::time::Instant::now();
        let body_begin = spawn + std::time::Duration::from_millis(5);
        let body_end = body_begin + std::time::Duration::from_millis(4);
        // Await starts after the task already finished.
        let await_start = body_end + std::time::Duration::from_millis(6);

        let (queue, body, leg_gap) =
            stored_head_split(spawn, body_begin, body_end, await_start);
        assert_eq!(queue, std::time::Duration::from_millis(5));
        assert_eq!(body, std::time::Duration::from_millis(4));
        assert_eq!(leg_gap, std::time::Duration::from_millis(15));
        // The analytic reconciliation is negative here (floored to zero by the
        // reader); the function itself only reports the raw spans.
        assert!(
            queue + body < leg_gap,
            "a task finished before the await makes queue + body < leg_gap"
        );
    }

    /// When the read does NOT overlap the legs (it is first polled at the
    /// await), `queue` is close to `leg_gap`. This is the load-bearing fact
    /// behind "not scheduling starvation": a starved worker would show
    /// `queue >> leg_gap` while a non-overlapping task shows `queue ≈ leg_gap`.
    #[test]
    fn stored_head_split_queue_tracks_leg_gap_when_not_overlapping() {
        let spawn = std::time::Instant::now();
        // Task body only begins at the await: queue == leg_gap.
        let body_begin = spawn + std::time::Duration::from_millis(16);
        let body_end = body_begin + std::time::Duration::from_millis(5);
        let await_start = body_begin;

        let (queue, body, leg_gap) = stored_head_split(spawn, body_begin, body_end, await_start);
        assert_eq!(queue, leg_gap, "no overlap: queue must equal leg_gap");
        assert_eq!(queue, std::time::Duration::from_millis(16));
        assert_eq!(body, std::time::Duration::from_millis(5));
        assert_ne!(queue, body, "queue and body must be distinct spans");
    }

    /// A starved worker (long spawn->begin, short body) must be distinguishable
    /// from a slow body (short spawn->begin, long body): the split preserves the
    /// two as independent measurements, not the same value.
    #[test]
    fn stored_head_split_keeps_queue_and_body_independent() {
        let spawn = std::time::Instant::now();
        let body_begin = spawn + std::time::Duration::from_millis(20); // queued
        let body_end = body_begin + std::time::Duration::from_millis(2); // fast
        let await_start = spawn + std::time::Duration::from_millis(30);

        let (queue, body, leg_gap) = stored_head_split(spawn, body_begin, body_end, await_start);
        assert_eq!(queue, std::time::Duration::from_millis(20));
        assert_eq!(body, std::time::Duration::from_millis(2));
        assert_eq!(leg_gap, std::time::Duration::from_millis(30));
        assert_ne!(queue, body);
    }

    /// Only resumed sessions can already have a stored head. If this ever
    /// flips, `Session::new` would either scan for a head that cannot exist
    /// (New/Cleared/Forked) or silently drop a resumed thread's title and
    /// stored presentation.
    #[test]
    fn only_resumed_sessions_need_a_stored_thread_head() {
        assert!(!needs_stored_thread_head(&InitialHistory::New));
        assert!(!needs_stored_thread_head(&InitialHistory::Cleared));
        assert!(!needs_stored_thread_head(&InitialHistory::Forked(Vec::new())));
        assert!(needs_stored_thread_head(&InitialHistory::Resumed(
            protocol::protocol::ResumedHistory {
                conversation_id: ThreadId::new(),
                history: Vec::new(),
                rollout_path: None,
            }
        )));
    }

    fn managed_features(enabled_features: &[Feature]) -> ManagedFeatures {
        let mut features = Features::with_defaults();
        for feature in enabled_features {
            features.enable(*feature);
        }
        ManagedFeatures::from(features)
    }

    fn auth_snapshot(auth_mode: AuthMode) -> RequestAuthSnapshot {
        RequestAuthSnapshot::Bearer(BearerRequestAuthSnapshot {
            auth_mode,
            token: None,
            account_id: None,
            chatgpt_user_id: None,
            is_workspace_account: false,
            is_fedramp_account: false,
        })
    }

    fn mcp_server(enabled: bool, required: bool) -> EffectiveMcpServer {
        EffectiveMcpServer::configured(McpServerConfig {
            transport: McpServerTransportConfig::Stdio {
                command: "mcp-server".to_string(),
                args: Vec::new(),
                env: None,
                env_vars: Vec::new(),
                cwd: None,
            },
            experimental_environment: None,
            startup_timeout_sec: None,
            tool_timeout_sec: None,
            enabled,
            required,
            supports_parallel_tool_calls: false,
            tool_exposure: Default::default(),
            disabled_reason: None,
            default_tools_approval_mode: None,
            enabled_tools: None,
            disabled_tools: None,
            scopes: None,
            oauth: None,
            oauth_resource: None,
            tools: Default::default(),
        })
    }

    #[test]
    fn mcp_startup_plan_sorts_only_enabled_required_servers() {
        let features = managed_features(&[]);
        let mcp_servers = HashMap::from([
            ("z-required".to_string(), mcp_server(true, true)),
            ("a-required".to_string(), mcp_server(true, true)),
            ("disabled-required".to_string(), mcp_server(false, true)),
            ("optional".to_string(), mcp_server(true, false)),
        ]);

        let plan = derive_session_mcp_startup_plan(&features, None, &mcp_servers);

        assert_eq!(
            plan.required_mcp_servers,
            vec!["a-required".to_string(), "z-required".to_string()]
        );
        assert_eq!(plan.enabled_mcp_server_count, 3);
        assert_eq!(plan.required_mcp_server_count, 2);
    }

    #[test]
    fn mcp_startup_plan_derives_auth_and_elicitation_flags() {
        let features = managed_features(&[Feature::Apps, Feature::AuthElicitation]);
        let mcp_servers = HashMap::new();

        let chatgpt_plan = derive_session_mcp_startup_plan(
            &features,
            Some(&auth_snapshot(AuthMode::Chatgpt)),
            &mcp_servers,
        );
        assert!(chatgpt_plan.host_owned_codex_apps_enabled);
        assert_eq!(
            chatgpt_plan.client_elicitation_support,
            McpClientElicitationSupport::AuthElicitation
        );

        let api_key_plan = derive_session_mcp_startup_plan(
            &features,
            Some(&auth_snapshot(AuthMode::ApiKey)),
            &mcp_servers,
        );
        assert!(!api_key_plan.host_owned_codex_apps_enabled);
        assert_eq!(
            api_key_plan.client_elicitation_support,
            McpClientElicitationSupport::AuthElicitation
        );
    }
}
