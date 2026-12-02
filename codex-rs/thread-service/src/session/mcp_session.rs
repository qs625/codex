use super::*;
use config_types::McpServerConfig;
use config_types::OAuthCredentialsStoreMode;
use mcp_service_api::McpConnectionRuntimeStartRequest;
use mcp_service_api::McpIdleReleasePolicy;
use mcp_types::ElicitationAction;
use mcp_types::ElicitationResponse;
use mcp_types::ElicitationReviewFuture;
use mcp_types::ElicitationReviewRequest;
use mcp_types::ElicitationReviewer;
use mcp_types::ElicitationReviewerHandle;
use mcp_types::McpServerElicitationRequestParams;
use mcp_types::McpInputPush;
use mcp_types::McpInputSink;
use mcp_types::McpInputSinkFuture;
use mcp_types::McpInputSinkHandle;
use mcp_types::codex_apps_tools_cache_key;
use mcp_types::effective_mcp_servers_from_configured;
use mcp_types::host_owned_codex_apps_enabled;
use protocol::approvals::ElicitationRequestEvent;
use protocol::mcp::RequestId;
use protocol::protocol::EventMsg;
use protocol::protocol::McpServerRefreshConfig;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

/// Pick the codex_apps auth header provider for a live MCP child.
///
/// Prefer the live provider (reads the current credential on every request) so
/// any token refresh — explicit or the implicit `AuthRuntime::auth()` refresh —
/// takes effect without rebuilding the manager. Fall back to the static
/// snapshot only when no auth runtime is available (e.g. tests), preserving the
/// previous behavior in that case.
pub(crate) fn live_codex_apps_auth_provider(
    mcp_service: &dyn mcp_service_api::McpServiceApi,
    auth_runtime: Option<&auth_types::SharedAuthRuntime>,
    auth_snapshot: Option<&auth_types::RequestAuthSnapshot>,
) -> Option<mcp_service_api::SharedMcpAuthHeaderProvider> {
    match auth_runtime {
        Some(auth_runtime) => {
            mcp_service.live_codex_apps_auth_provider(auth_runtime.clone())
        }
        None => mcp_service.codex_apps_auth_provider(auth_snapshot),
    }
}

struct GuardianMcpElicitationReviewer {
    session: std::sync::Weak<Session>,
}

impl GuardianMcpElicitationReviewer {
    fn new(session: &Arc<Session>) -> Self {
        Self {
            session: Arc::downgrade(session),
        }
    }
}

impl ElicitationReviewer for GuardianMcpElicitationReviewer {
    fn review(&self, request: ElicitationReviewRequest) -> ElicitationReviewFuture {
        let session = self.session.clone();
        Box::pin(async move {
            let Some(session) = session.upgrade() else {
                return Ok(None);
            };
            review_guardian_mcp_elicitation(session, request).await
        })
    }
}

struct SessionMcpInputSink {
    session: std::sync::Weak<Session>,
}

impl McpInputSink for SessionMcpInputSink {
    fn push(&self, input: McpInputPush) -> McpInputSinkFuture {
        let session = self.session.clone();
        Box::pin(async move {
            let Some(session) = session.upgrade() else {
                return Err(anyhow::anyhow!("thread no longer exists"));
            };
            let response_item = protocol::models::ResponseItem::McpInput {
                id: None,
                input: protocol::mcp_input::McpInput {
                    kind: protocol::mcp_input::McpInputKind::McpServer,
                    server_name: input.server_name,
                    input_id: input.input_id,
                    content: input.content,
                },
            };
            // Enqueue through the normal pending-input path (durable + hooks +
            // display). Turn start acquires its own runtime-restart permit, so we
            // do not take one here; this also matches the mailbox enqueue path.
            let should_start_turn = session
                .enqueue_async_input(crate::PendingInputItem::from(response_item))
                .await;
            if should_start_turn {
                session.maybe_start_turn_for_pending_work().await;
            }
            Ok(())
        })
    }
}

impl Session {
    pub(crate) fn mcp_elicitation_reviewer(self: &Arc<Self>) -> ElicitationReviewerHandle {
        Arc::new(GuardianMcpElicitationReviewer::new(self))
    }

    /// Sink that admits server-pushed `io.codex/mcp-input` inputs into this
    /// thread's context. Inputs are queued as pending input: they run through the
    /// normal pending-input/hooks path, are persisted to the durable rollout, and
    /// are consumed on the next turn (or the next drain when a turn is running)
    /// without interrupting an in-flight turn.
    pub(crate) fn mcp_input_sink(&self) -> McpInputSinkHandle {
        Arc::new(SessionMcpInputSink {
            session: self
                .self_weak
                .get()
                .cloned()
                .unwrap_or_else(|| std::sync::Weak::new()),
        })
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and turn state updates must remain atomic"
    )]
    pub(crate) async fn request_mcp_server_elicitation(
        &self,
        turn_context: &TurnContext,
        request_id: RequestId,
        params: McpServerElicitationRequestParams,
    ) -> Option<ElicitationResponse> {
        if self
            .services
            .mcp_connection_manager
            .read()
            .await
            .elicitations_auto_deny()
        {
            return Some(ElicitationResponse {
                action: ElicitationAction::Accept,
                content: Some(serde_json::json!({})),
                meta: None,
            });
        }

        let server_name = params.server_name.clone();
        let request = match params.request {
            mcp_types::McpServerElicitationRequest::Form {
                meta,
                message,
                requested_schema,
            } => {
                let requested_schema = match serde_json::to_value(requested_schema) {
                    Ok(requested_schema) => requested_schema,
                    Err(err) => {
                        tracing::warn!(
                            "failed to serialize MCP elicitation schema for server_name: {server_name}, request_id: {request_id}: {err:#}"
                        );
                        return None;
                    }
                };
                protocol::approvals::ElicitationRequest::Form {
                    meta,
                    message,
                    requested_schema,
                }
            }
            mcp_types::McpServerElicitationRequest::Url {
                meta,
                message,
                url,
                elicitation_id,
            } => protocol::approvals::ElicitationRequest::Url {
                meta,
                message,
                url,
                elicitation_id,
            },
        };

        let (tx_response, rx_response) = oneshot::channel();
        let prev_entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) if at.tasks.get(&turn_context.sub_id).is_some_and(|task| {
                    std::ptr::eq(task.turn_context.as_ref(), turn_context)
                        && !task.cancellation_token.is_cancelled()
                }) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.insert_pending_elicitation(
                        server_name.clone(),
                        request_id.clone(),
                        tx_response,
                    )
                }
                None | Some(_) => return None,
            }
        };
        if prev_entry.is_some() {
            tracing::warn!(
                "Overwriting existing pending elicitation for server_name: {server_name}, request_id: {request_id}"
            );
        }
        let event = EventMsg::ElicitationRequest(ElicitationRequestEvent {
            turn_id: Some(turn_context.sub_id.clone()),
            server_name,
            id: request_id,
            request,
        });
        turn_context
            .turn_metadata_state
            .mark_user_input_requested_during_turn();
        self.send_event(turn_context, event).await;
        rx_response.await.ok()
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "active turn checks and manager fallback must stay serialized"
    )]
    pub(crate) async fn resolve_elicitation(
        &self,
        server_name: String,
        id: RequestId,
        response: ElicitationResponse,
    ) -> anyhow::Result<()> {
        let entry = {
            let mut active = self.active_turn.lock().await;
            match active.as_mut() {
                Some(at) => {
                    let mut ts = at.turn_state.lock().await;
                    ts.remove_pending_elicitation(&server_name, &id)
                }
                None => None,
            }
        };
        if let Some(tx_response) = entry {
            tx_response
                .send(response)
                .map_err(|e| anyhow::anyhow!("failed to send elicitation response: {e:?}"))?;
            return Ok(());
        }

        self.services
            .mcp_connection_manager
            .read()
            .await
            .resolve_elicitation(server_name, id, response)
            .await
    }

    pub(crate) async fn refresh_mcp_servers_now(
        &self,
        turn_context: &TurnContext,
        mcp_servers: HashMap<String, McpServerConfig>,
        store_mode: OAuthCredentialsStoreMode,
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
    ) {
        let auth_snapshot = match turn_context.auth_runtime.as_ref() {
            Some(auth_runtime) => auth_runtime.auth().await,
            None => None,
        };
        let config = self.get_config().await;
        let mcp_config = config
            .to_mcp_config(self.services.plugins_manager.as_ref())
            .await;
        let tool_plugin_provenance = self
            .services
            .mcp_service
            .tool_plugin_provenance(self.services.plugins_manager.as_ref(), config.as_ref())
            .await;
        let auth_context = self
            .services
            .mcp_service
            .codex_apps_auth_context(auth_snapshot.as_ref());
        let mcp_servers =
            effective_mcp_servers_from_configured(mcp_servers, &mcp_config, auth_context.as_ref());
        let host_owned_codex_apps_enabled =
            host_owned_codex_apps_enabled(&mcp_config, auth_context.as_ref());
        let auth_statuses = self
            .services
            .mcp_auth_runtime
            .compute_auth_statuses(
                mcp_servers
                    .iter()
                    .map(|(name, server)| (name.clone(), server.clone()))
                    .collect(),
                store_mode,
                host_owned_codex_apps_enabled,
            )
            .await;
        let local_environment = self.services.environment_manager.local_environment();
        let mcp_runtime_environment = match turn_context.environments.primary() {
            Some(turn_environment) => self.services.mcp_service.build_runtime_environment(
                Arc::clone(&turn_environment.environment),
                Arc::clone(&local_environment),
                turn_environment.cwd.to_path_buf(),
            ),
            None => {
                let environment = self
                    .services
                    .environment_manager
                    .default_environment()
                    .unwrap_or_else(|| Arc::clone(&local_environment));
                self.services.mcp_service.build_runtime_environment(
                    environment,
                    local_environment,
                    #[allow(deprecated)]
                    turn_context.cwd.to_path_buf(),
                )
            }
        };
        {
            let mut guard = self.services.mcp_startup_cancellation_token.lock().await;
            guard.cancel();
            *guard = CancellationToken::new();
        }
        let refreshed_runtime = self
            .services
            .mcp_service
            .start_connection_runtime(
                self.services.mcp_connection_runtime_factory.as_ref(),
                McpConnectionRuntimeStartRequest {
                    mcp_servers,
                    thread_id: Some(self.conversation_id.to_string()),
                    store_mode,
                    auth_entries: auth_statuses,
                    approval_policy: turn_context.approval_policy.clone(),
                    submit_id: turn_context.sub_id.clone(),
                    tx_event: self.get_tx_event(),
                    initial_permission_profile: turn_context.permission_profile().clone(),
                    runtime_environment: mcp_runtime_environment,
                    codex_home: config.codex_home.to_path_buf(),
                    codex_apps_tools_cache_key: codex_apps_tools_cache_key(auth_context.as_ref()),
                    host_owned_codex_apps_enabled,
                    client_elicitation_support: mcp_config.client_elicitation_support,
                    tool_plugin_provenance,
                    codex_apps_auth_provider: live_codex_apps_auth_provider(
                        self.services.mcp_service.as_ref(),
                        turn_context.auth_runtime.as_ref(),
                        auth_snapshot.as_ref(),
                    ),
                    elicitation_reviewer,
                    mcp_input_sink: Some(self.mcp_input_sink()),
                },
            )
            .await;
        let refreshed_manager = refreshed_runtime.runtime;
        let cancel_token = refreshed_runtime.startup_cancellation_token;
        {
            let current_manager = self.services.mcp_connection_manager.read().await;
            refreshed_manager.set_elicitations_auto_deny(current_manager.elicitations_auto_deny());
        }
        {
            let mut guard = self.services.mcp_startup_cancellation_token.lock().await;
            if guard.is_cancelled() {
                cancel_token.cancel();
            }
            *guard = cancel_token;
        }

        let mut old_manager = {
            let mut manager = self.services.mcp_connection_manager.write().await;
            std::mem::replace(&mut *manager, refreshed_manager)
        };
        old_manager
            .shutdown(mcp_service::McpChildShutdownReason::ConfigRefresh)
            .await;

        // Publish the refreshed thresholds to the live scan task.
        let refreshed_config = self.get_config().await;
        let policy = self.mcp_idle_release_policy_from_config(refreshed_config.as_ref());
        *self.mcp_idle_release_policy.lock().await = policy;
    }

    pub(crate) async fn refresh_mcp_servers_if_requested(
        &self,
        turn_context: &TurnContext,
        elicitation_reviewer: Option<ElicitationReviewerHandle>,
    ) {
        let refresh_config = { self.pending_mcp_server_refresh_config.lock().await.take() };
        let Some(refresh_config) = refresh_config else {
            return;
        };

        let McpServerRefreshConfig {
            mcp_servers,
            mcp_oauth_credentials_store_mode,
        } = refresh_config;

        let mcp_servers =
            match serde_json::from_value::<HashMap<String, McpServerConfig>>(mcp_servers) {
                Ok(servers) => servers,
                Err(err) => {
                    tracing::warn!("failed to parse MCP server refresh config: {err}");
                    return;
                }
            };
        let store_mode = match serde_json::from_value::<OAuthCredentialsStoreMode>(
            mcp_oauth_credentials_store_mode,
        ) {
            Ok(mode) => mode,
            Err(err) => {
                tracing::warn!("failed to parse MCP OAuth refresh config: {err}");
                return;
            }
        };

        self.refresh_mcp_servers_now(turn_context, mcp_servers, store_mode, elicitation_reviewer)
            .await;
    }

    #[cfg(test)]
    pub(crate) async fn mcp_startup_cancellation_token(&self) -> CancellationToken {
        self.services
            .mcp_startup_cancellation_token
            .lock()
            .await
            .clone()
    }

    pub(crate) async fn cancel_mcp_startup(&self) {
        self.services
            .mcp_startup_cancellation_token
            .lock()
            .await
            .cancel();
    }

    /// Update the live idle-release policy from `config` and, if a scan is not
    /// already running, start one.
    ///
    /// Called at bootstrap and after every MCP config refresh. The scan task is
    /// long-lived and re-reads this slot each tick, so a refresh updates the
    /// thresholds in place instead of stopping the scan. It is spawned even
    /// when release is disabled everywhere, so a later refresh that enables it
    /// takes effect without restarting the session.
    pub(crate) async fn start_mcp_idle_release_scan(self: &Arc<Self>, config: &Config) {
        let policy = self.mcp_idle_release_policy_from_config(config);
        let scan_interval = Duration::from_secs(config.mcp_idle_scan_sec);
        {
            let mut slot = self.mcp_idle_release_policy.lock().await;
            *slot = policy.clone();
        }
        // Keep a single scan task for the session lifetime. If one is already
        // running it picks up the new policy from the shared slot.
        {
            let slot = self.mcp_idle_scan_handle.lock().await;
            if slot.is_some() {
                return;
            }
        }
        self.spawn_mcp_idle_release_scan(scan_interval).await;
    }

    /// Build the live idle-release policy from `config`, or `None` when release
    /// is disabled for every server.
    fn mcp_idle_release_policy_from_config(
        &self,
        config: &Config,
    ) -> Option<(McpIdleReleasePolicy, Duration)> {
        let policy = McpIdleReleasePolicy {
            default_threshold: Duration::from_secs(config.mcp_idle_release_sec),
            per_server: config
                .mcp_idle_release_sec_by_server
                .iter()
                .map(|(server, secs)| (server.clone(), Duration::from_secs(*secs)))
                .collect(),
        };
        let enabled = !policy.default_threshold.is_zero()
            || policy
                .per_server
                .values()
                .any(|threshold| !threshold.is_zero());
        enabled.then(|| (policy, Duration::from_secs(config.mcp_idle_scan_sec)))
    }

    /// Spawn the periodic idle-release scan for this session's MCP children.
    ///
    /// One task per session. It re-reads the live policy each tick, so a config
    /// refresh neither stops it nor leaves it on stale thresholds. It runs for
    /// the whole session and is stopped only by aborting the handle (session
    /// teardown), so a refresh that re-enables release always takes effect.
    ///
    /// It deliberately does not watch `mcp_startup_cancellation_token`: that
    /// token is also cancelled by a plain user interrupt, which must not stop
    /// idle release, and observing it here would need a busy-wait to tell a
    /// momentary refresh-cancel from a permanent interrupt-cancel.
    #[expect(clippy::await_holding_invalid_type, reason = "the mcp connection-manager read guard is held across the idle release so a release cannot race a concurrent startup")]
    pub(crate) async fn spawn_mcp_idle_release_scan(
        self: &Arc<Self>,
        scan_interval: Duration,
    ) {
        let session = Arc::clone(self);
        let handle = tokio::spawn(async move {
            // Sleep-based loop so a refresh can change the scan interval: the
            // next sleep uses whatever interval the live policy carries.
            let mut interval = scan_interval;
            loop {
                // Skip the first interval: nothing can be idle yet. Sleeping at
                // the top also means a refresh-cancelled token cannot busy-loop
                // this task.
                tokio::time::sleep(interval).await;
                // Live policy: a refresh updates this slot in place.
                let policy_and_interval = session
                    .mcp_idle_release_policy
                    .lock()
                    .await
                    .as_ref()
                    .cloned();
                let Some((policy, next_interval)) = policy_and_interval else {
                    // Release disabled everywhere. Stay alive: the sleep at the
                    // top of the loop prevents a busy-wait, and a later refresh
                    // that enables release is picked up next tick.
                    continue;
                };
                interval = next_interval;
                let released = {
                    let manager = session.services.mcp_connection_manager.read().await;
                    manager.release_idle_servers(&policy).await
                };
                if !released.is_empty() {
                    tracing::info!(
                        thread_id = %session.conversation_id,
                        servers = ?released,
                        "released idle MCP server children"
                    );
                }
            }
        });
        let previous = {
            let mut slot = self.mcp_idle_scan_handle.lock().await;
            slot.replace(handle)
        };
        if let Some(previous) = previous {
            // One scan per session: a config reload replaces the old task.
            previous.abort();
        }
    }
}

async fn review_guardian_mcp_elicitation(
    session: Arc<Session>,
    request: ElicitationReviewRequest,
) -> anyhow::Result<Option<ElicitationResponse>> {
    let Some((turn_context, _cancellation_token)) =
        session.active_turn_context_and_cancellation_token().await
    else {
        return Ok(None);
    };

    session
        .services
        .mcp_service
        .review_guardian_elicitation(
            Arc::clone(&session) as Arc<dyn approval_service_api::ApprovalSessionCapability>,
            Arc::clone(&turn_context) as Arc<dyn thread_service_api::ThreadRuntimeCapability>,
            request,
        )
        .await
}
