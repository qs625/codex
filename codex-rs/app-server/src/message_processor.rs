use std::collections::HashSet;
use std::future::Future;
use std::sync::Arc;
use std::sync::OnceLock;
use std::sync::Weak;
use std::sync::atomic::AtomicBool;

use crate::attestation::app_server_attestation_provider;
use crate::config_manager::ConfigManager;
use crate::connection_rpc_gate::ConnectionRpcGate;
use crate::error_code::invalid_request;
use crate::extensions::FileSubscriptionThreadHost;
use crate::extensions::thread_extensions;
use crate::fs_watch::FsWatchManager;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::ConnectionRequestId;
use crate::outgoing_message::OutgoingMessageSender;
use crate::outgoing_message::RequestContext;
use crate::request_processors::AccountRequestProcessor;
use crate::request_processors::CatalogRequestProcessor;
use crate::request_processors::CommandExecRequestProcessor;
use crate::request_processors::ConfigRequestProcessor;
use crate::request_processors::EnvironmentRequestProcessor;
use crate::request_processors::ExternalAgentConfigRequestProcessor;
use crate::request_processors::FeedbackRequestProcessor;
use crate::request_processors::FsRequestProcessor;
use crate::request_processors::InitializeRequestProcessor;
use crate::request_processors::MarketplaceRequestProcessor;
use crate::request_processors::McpRequestProcessor;
use crate::request_processors::PluginRequestProcessor;
use crate::request_processors::ProcessExecRequestProcessor;
use crate::request_processors::RemoteControlRequestProcessor;
use crate::request_processors::SearchRequestProcessor;
use crate::request_processors::ThreadGoalRequestProcessor;
use crate::request_processors::ThreadRequestProcessor;
use crate::request_processors::TurnRequestProcessor;
use crate::request_processors::WindowsSandboxRequestProcessor;
use crate::request_processors::WorkflowRequestProcessor;
use crate::request_serialization::QueuedInitializedRequest;
use crate::request_serialization::RequestSerializationQueueKey;
use crate::request_serialization::RequestSerializationQueues;
use crate::skills_watcher::SkillsWatcher;
use crate::thread_state::ConnectionCapabilities;
use crate::thread_state::HostLifecycleRegistrationError;
use crate::thread_state::ThreadStateManager;
use crate::thread_store_factory::thread_store_from_config;
use crate::transport::AppServerTransport;
use crate::transport::RemoteControlHandle;
use app_server_protocol::ChatgptAuthTokensRefreshParams;
use app_server_protocol::ChatgptAuthTokensRefreshReason;
use app_server_protocol::ChatgptAuthTokensRefreshResponse;
use app_server_protocol::ClientLifecycleRegisterResponse;
use app_server_protocol::ClientLifecycleShutdownResponse;
use app_server_protocol::ClientNotification;
use app_server_protocol::ClientRequest;
use app_server_protocol::ClientResponsePayload;
use app_server_protocol::ConfigWarningNotification;
use app_server_protocol::ExperimentalApi;
use app_server_protocol::JSONRPCError;
use app_server_protocol::JSONRPCErrorError;
use app_server_protocol::JSONRPCNotification;
use app_server_protocol::JSONRPCRequest;
use app_server_protocol::JSONRPCResponse;
use app_server_protocol::ServerRequestPayload;
use app_server_protocol::experimental_required_message;
use async_trait::async_trait;
use analytics::AnalyticsEventsClient;
use analytics::AppServerRpcTransport;
use arg0::Arg0DispatchPaths;
use auth_types::AuthMode as LoginAuthMode;
use chatgpt::workspace_settings;
use exec_server::EnvironmentManager;
use feedback::Feedback;
use login::AuthManager;
use login::AuthMethod;
use login::auth::ExternalAuth;
use login::auth::ExternalAuthRefreshContext;
use login::auth::ExternalAuthRefreshError;
use login::auth::ExternalAuthRefreshReason;
use login::auth::ExternalAuthTokens;
use login::model_provider_auth_manager;
use terminal_detection::user_agent;
use exec_server_api::ExecEnvironmentProvider;
use plugin_service::PluginAnalyticsEventSink;
use plugin_service::PluginsManager;
use plugin_service::RemotePluginAuth;
use plugin_service::RemotePluginAuthFuture;
use plugin_service::RemotePluginAuthProvider;
use plugin_service_api::PluginTelemetryMetadata;
use protocol::ThreadId;
use protocol::protocol::SessionSource;
use protocol::protocol::W3cTraceContext;
use rollout::StateDbHandle;
use state::log_db::LogDbLayer;
use state_api::SharedStateDbRuntime;
use thread_service::ThreadAuthRuntimes;
use thread_service::ThreadService;
use thread_service::config::Config;
use tokio::sync::Mutex;
use tokio::sync::OnceCell;
use tokio::sync::broadcast;
use tokio::sync::watch;
use tokio::time::Duration;
use tokio::time::timeout;
use tracing::Instrument;

const HOST_LIFECYCLE_CLIENT_NAME: &str = "root_worker_prototype_electron";

pub(crate) fn is_host_lifecycle_connection(
    transport: &AppServerTransport,
    client_name: Option<&str>,
) -> bool {
    matches!(transport, AppServerTransport::Stdio)
        && client_name == Some(HOST_LIFECYCLE_CLIENT_NAME)
}

const EXTERNAL_AUTH_REFRESH_TIMEOUT: Duration = Duration::from_secs(10);

struct LoginRemotePluginAuthProvider {
    auth_manager: Arc<AuthManager>,
}

impl RemotePluginAuthProvider for LoginRemotePluginAuthProvider {
    fn remote_plugin_auth(&self) -> RemotePluginAuthFuture {
        let auth_manager = Arc::clone(&self.auth_manager);
        Box::pin(async move {
            auth_manager
                .auth()
                .await
                .as_ref()
                .map(remote_plugin_auth_from_codex_auth)
        })
    }
}

fn remote_plugin_auth_from_codex_auth(auth: &AuthMethod) -> RemotePluginAuth {
    RemotePluginAuth::new(
        auth.request_auth_snapshot(),
        auth.get_account_id(),
        auth.get_chatgpt_user_id(),
        auth.is_workspace_account(),
    )
}

#[derive(Clone)]
struct ExternalAuthRefreshBridge {
    outgoing: Arc<OutgoingMessageSender>,
}

fn external_auth_refresh_transport_error(message: String) -> ExternalAuthRefreshError {
    ExternalAuthRefreshError::transient(std::io::Error::other(message))
}

fn external_auth_refresh_protocol_error(message: String) -> ExternalAuthRefreshError {
    ExternalAuthRefreshError::permanent(message)
}

struct AppServerPluginAnalyticsEventSink {
    analytics_events_client: AnalyticsEventsClient,
}

impl PluginAnalyticsEventSink for AppServerPluginAnalyticsEventSink {
    fn track_plugin_installed(&self, plugin: PluginTelemetryMetadata) {
        self.analytics_events_client.track_plugin_installed(plugin);
    }

    fn track_plugin_uninstalled(&self, plugin: PluginTelemetryMetadata) {
        self.analytics_events_client
            .track_plugin_uninstalled(plugin);
    }
}

#[async_trait]
impl ExternalAuth for ExternalAuthRefreshBridge {
    fn auth_mode(&self) -> LoginAuthMode {
        LoginAuthMode::Chatgpt
    }

    async fn refresh(
        &self,
        context: ExternalAuthRefreshContext,
    ) -> Result<ExternalAuthTokens, ExternalAuthRefreshError> {
        let params = ChatgptAuthTokensRefreshParams {
            reason: match context.reason {
                ExternalAuthRefreshReason::Unauthorized => {
                    ChatgptAuthTokensRefreshReason::Unauthorized
                }
            },
            previous_account_id: context.previous_account_id,
        };

        let (request_id, rx) = self
            .outgoing
            .send_request(ServerRequestPayload::ChatgptAuthTokensRefresh(params))
            .await;

        let result = match timeout(EXTERNAL_AUTH_REFRESH_TIMEOUT, rx).await {
            Ok(result) => {
                // Two failure scenarios:
                // 1) `oneshot::Receiver` failed (sender dropped) => request canceled/channel closed.
                // 2) client answered with JSON-RPC error payload => propagate code/message.
                let result = result.map_err(|err| {
                    external_auth_refresh_transport_error(format!(
                        "auth refresh request canceled: {err}"
                    ))
                })?;
                result.map_err(|err| {
                    external_auth_refresh_protocol_error(format!(
                        "auth refresh request failed: code={} message={}",
                        err.code, err.message
                    ))
                })?
            }
            Err(_) => {
                let _canceled = self.outgoing.cancel_request(&request_id).await;
                return Err(external_auth_refresh_transport_error(format!(
                    "auth refresh request timed out after {}s",
                    EXTERNAL_AUTH_REFRESH_TIMEOUT.as_secs()
                )));
            }
        };

        let response: ChatgptAuthTokensRefreshResponse = serde_json::from_value(result)
            .map_err(|error| external_auth_refresh_protocol_error(error.to_string()))?;

        Ok(ExternalAuthTokens::chatgpt(
            response.access_token,
            response.chatgpt_account_id,
            response.chatgpt_plan_type,
        ))
    }
}

pub(crate) struct MessageProcessor {
    #[cfg(test)]
    turn_ack_test_budget: Option<TurnAckBudget>,
    outgoing: Arc<OutgoingMessageSender>,
    account_processor: AccountRequestProcessor,
    catalog_processor: CatalogRequestProcessor,
    command_exec_processor: CommandExecRequestProcessor,
    process_exec_processor: ProcessExecRequestProcessor,
    config_processor: ConfigRequestProcessor,
    environment_processor: EnvironmentRequestProcessor,
    external_agent_config_processor: ExternalAgentConfigRequestProcessor,
    feedback_processor: FeedbackRequestProcessor,
    fs_processor: FsRequestProcessor,
    initialize_processor: InitializeRequestProcessor,
    marketplace_processor: MarketplaceRequestProcessor,
    mcp_processor: McpRequestProcessor,
    plugin_processor: PluginRequestProcessor,
    remote_control_processor: RemoteControlRequestProcessor,
    search_processor: SearchRequestProcessor,
    thread_goal_processor: ThreadGoalRequestProcessor,
    thread_processor: ThreadRequestProcessor,
    turn_processor: TurnRequestProcessor,
    windows_sandbox_processor: WindowsSandboxRequestProcessor,
    workflow_processor: WorkflowRequestProcessor,
    thread_state_manager: ThreadStateManager,
    request_serialization_queues: RequestSerializationQueues,
    runtime_shutdown: OnceCell<futures::future::Shared<futures::future::BoxFuture<'static, Result<(), String>>>>,
}

/// Time-windowed allowance shared by every rate-limited diagnostic budget.
///
/// A permanent one-shot counter would stop producing evidence for the rest of
/// the process lifetime once exhausted, so the allowance refills at the start
/// of each window instead.
#[derive(Debug)]
struct WindowedBudget {
    /// `(window_start, remaining_in_window)`, kept together so a rollover and
    /// the decrement that follows it happen under one lock.
    state: std::sync::Mutex<(std::time::Instant, usize)>,
    per_window: usize,
    window: std::time::Duration,
}

impl WindowedBudget {
    const DEFAULT_WINDOW: std::time::Duration = std::time::Duration::from_secs(60);

    fn new(per_window: usize, window: std::time::Duration) -> Self {
        Self {
            state: std::sync::Mutex::new((std::time::Instant::now(), per_window)),
            per_window,
            window,
        }
    }

    fn default_windowed(per_window: usize) -> Self {
        Self::new(per_window, Self::DEFAULT_WINDOW)
    }

    /// Test constructor: a single-shot allowance with a window long enough that
    /// the existing tracing tests still measure exactly one turn.
    #[cfg(test)]
    fn for_test(per_window: usize) -> Self {
        Self::new(per_window, std::time::Duration::from_secs(3600))
    }

    /// Test constructor with an explicit window so a test can prove the
    /// allowance refills instead of exhausting for good.
    #[cfg(test)]
    fn with_window(per_window: usize, window: std::time::Duration) -> Self {
        Self::new(per_window, window)
    }

    /// Consume one slot if any remain in the current window, refilling first if
    /// the window has elapsed.
    fn try_acquire(&self) -> bool {
        let now = std::time::Instant::now();
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if now.duration_since(state.0) >= self.window {
            *state = (now, self.per_window);
        }
        if state.1 == 0 {
            return false;
        }
        state.1 -= 1;
        true
    }
}

/// Time-windowed allowance for the opt-in `turn/start` ack timing event.
///
/// The ack event is a hot-path diagnostic, so it stays rate limited rather than
/// firing on every turn.
///
/// Each connection owns its own budget, which keeps one busy connection from
/// starving another and lets the allowance die with the connection (no shared
/// map to clean up).
#[derive(Debug)]
pub(crate) struct TurnAckBudget {
    inner: WindowedBudget,
}

impl TurnAckBudget {
    const DEFAULT_PER_WINDOW: usize = 256;

    fn default_windowed() -> Self {
        Self {
            inner: WindowedBudget::default_windowed(Self::DEFAULT_PER_WINDOW),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(per_window: usize) -> Self {
        Self {
            inner: WindowedBudget::for_test(per_window),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_window(per_window: usize, window: std::time::Duration) -> Self {
        Self {
            inner: WindowedBudget::with_window(per_window, window),
        }
    }

    /// Consume one slot if any remain in the current window. Returns whether
    /// this turn should be measured.
    fn try_acquire(&self) -> bool {
        self.inner.try_acquire()
    }
}

/// Pick the budget that gates the turn/start ack timing.
///
/// An explicit test budget wins unconditionally so a test can force one ack.
/// Otherwise the per-connection budget applies regardless of the provider-phase
/// marker: the marker only governs provider-wait tracing, while the ack sample
/// is needed from normal installs too. The budget keeps this cheap by capping
/// the event at one per window per connection.
fn select_turn_ack_budget<'a>(
    test_budget: Option<&'a TurnAckBudget>,
    connection_budget: &'a TurnAckBudget,
) -> Option<&'a TurnAckBudget> {
    test_budget.or(Some(connection_budget))
}

/// Rate limit for routine per-request INFO timings.
///
/// Log rows are pruned per thread partition (10 MiB / 1000 rows, oldest first),
/// so an unbounded INFO stream from repeated requests would evict older
/// WARN/ERROR rows for the same thread. This budget keeps routine INFO samples
/// rare; slow or failed requests are always reported at WARN and never budgeted.
#[derive(Debug)]
pub(crate) struct ThreadReadInfoBudget {
    /// Same windowed shape as [`TurnAckBudget`], sized for a lower-rate signal.
    inner: WindowedBudget,
}

impl ThreadReadInfoBudget {
    const DEFAULT_PER_WINDOW: usize = 8;

    #[cfg(test)]
    fn new(per_window: usize, window: std::time::Duration) -> Self {
        Self {
            inner: WindowedBudget::new(per_window, window),
        }
    }

    fn default_windowed() -> Self {
        Self {
            inner: WindowedBudget::default_windowed(Self::DEFAULT_PER_WINDOW),
        }
    }

    #[cfg(test)]
    pub(crate) fn for_test(per_window: usize) -> Self {
        Self {
            inner: WindowedBudget::for_test(per_window),
        }
    }

    /// Consume one routine INFO slot for the current window.
    pub(crate) fn try_acquire(&self) -> bool {
        self.inner.try_acquire()
    }
}

/// Log level for one completed `thread/read` summary.
///
/// Slow or failed reads are always WARN and bypass the INFO budget, so they can
/// never be dropped. Routine reads are INFO only while the connection budget
/// allows; once it is spent the summary is skipped entirely, so repeated reads
/// cannot churn a thread's log partition.
pub(crate) fn thread_read_log_level(
    total_ms: f64,
    failed: bool,
    budget_allows_info: bool,
) -> Option<tracing::Level> {
    if failed || total_ms >= 200.0 {
        Some(tracing::Level::WARN)
    } else if budget_allows_info {
        Some(tracing::Level::INFO)
    } else {
        None
    }
}

/// Spawn the app-server's single global MCP push channel for any push-capable
/// HTTP server in config (lark today).
///
/// The channel outlives individual threads so an offline thread can still
/// receive server pushes. It routes each push to the thread named in
/// `_meta.threadId` (see `mcp_push_channel::PushChannelInputSink`). Servers with
/// no global push channel (stdio, or non-push servers) are left untouched.
fn start_mcp_push_channel(
    config: Arc<Config>,
    environment_manager: Arc<EnvironmentManager>,
    thread_processor: crate::request_processors::thread_processor::ThreadRequestProcessor,
) {
    use config_types::McpServerTransportConfig;

    let delivery: Arc<dyn crate::mcp_push_channel::PushInputDelivery> = Arc::new(thread_processor);
    let sink: mcp_types::McpPushChannelSinkHandle =
        Arc::new(crate::mcp_push_channel::PushChannelInputSink::new(delivery));

    let environment = environment_manager
        .default_environment()
        .unwrap_or_else(|| environment_manager.local_environment());
    let local_http_client: Arc<dyn exec_server_api::HttpClient> =
        Arc::new(exec_server::ReqwestHttpClient);
    let runtime_environment = mcp_service_api::McpRuntimeEnvironment::new(
        mcp_service_api::McpRuntimeEnvironmentParams {
            remote_available: environment.is_remote(),
            remote_exec_backend: environment.get_exec_backend(),
            local_http_client,
            remote_http_client: environment.get_http_client(),
            fallback_cwd: config.cwd.to_path_buf(),
        },
    );
    let store_mode = config.mcp_oauth_credentials_store_mode;

    for (server_name, server) in config.mcp_servers.iter() {
        if !server.enabled {
            continue;
        }
        let McpServerTransportConfig::StreamableHttp {
            url,
            bearer_token_env_var,
            http_headers,
            env_http_headers,
        } = &server.transport
        else {
            continue;
        };
        // Only servers that actually push need a global channel. Today that is
        // lark; a server without pushes never sends on it, so wiring one costs
        // only an idle connection.
        if server_name != "lark" {
            continue;
        }
        let bearer_token = bearer_token_env_var
            .as_deref()
            .and_then(|var| std::env::var(var).ok());
        let push_config = mcp_service::PushChannelConfig {
            server_name: server_name.clone(),
            url: url.clone(),
            bearer_token,
            http_headers: http_headers.clone(),
            env_http_headers: env_http_headers.clone(),
            store_mode,
        };
        let runtime_environment = runtime_environment.clone();
        let sink = Arc::clone(&sink);
        tokio::spawn(async move {
            mcp_service::run_push_channel(push_config, runtime_environment, sink).await;
        });
    }
}

#[derive(Debug)]
pub(crate) struct ConnectionSessionState {
    pub(crate) rpc_gate: Arc<ConnectionRpcGate>,
    initialized: OnceLock<InitializedConnectionSessionState>,
    turn_ack_budget: TurnAckBudget,
    thread_read_info_budget: Arc<ThreadReadInfoBudget>,
    thread_request_info_budget: Arc<ThreadReadInfoBudget>,
}

#[derive(Debug)]
pub(crate) struct InitializedConnectionSessionState {
    pub(crate) experimental_api_enabled: bool,
    pub(crate) opted_out_notification_methods: HashSet<String>,
    pub(crate) app_server_client_name: String,
    pub(crate) client_version: String,
    pub(crate) request_attestation: bool,
}

impl Default for ConnectionSessionState {
    fn default() -> Self {
        Self::new()
    }
}

impl ConnectionSessionState {
    pub(crate) fn new() -> Self {
        Self {
            rpc_gate: Arc::new(ConnectionRpcGate::new()),
            initialized: OnceLock::new(),
            turn_ack_budget: TurnAckBudget::default_windowed(),
            thread_read_info_budget: Arc::new(ThreadReadInfoBudget::default_windowed()),
            thread_request_info_budget: Arc::new(ThreadReadInfoBudget::default_windowed()),
        }
    }

    pub(crate) fn initialized(&self) -> bool {
        self.initialized.get().is_some()
    }

    pub(crate) fn experimental_api_enabled(&self) -> bool {
        self.initialized
            .get()
            .is_some_and(|session| session.experimental_api_enabled)
    }

    pub(crate) fn opted_out_notification_methods(&self) -> HashSet<String> {
        self.initialized
            .get()
            .map(|session| session.opted_out_notification_methods.clone())
            .unwrap_or_default()
    }

    pub(crate) fn app_server_client_name(&self) -> Option<&str> {
        self.initialized
            .get()
            .map(|session| session.app_server_client_name.as_str())
    }

    pub(crate) fn client_version(&self) -> Option<&str> {
        self.initialized
            .get()
            .map(|session| session.client_version.as_str())
    }

    pub(crate) fn request_attestation(&self) -> bool {
        self.initialized
            .get()
            .is_some_and(|session| session.request_attestation)
    }

    pub(crate) fn initialize(&self, session: InitializedConnectionSessionState) -> Result<(), ()> {
        self.initialized.set(session).map_err(|_| ())
    }
}

pub(crate) struct MessageProcessorArgs {
    pub(crate) outgoing: Arc<OutgoingMessageSender>,
    pub(crate) analytics_events_client: AnalyticsEventsClient,
    pub(crate) arg0_paths: Arg0DispatchPaths,
    pub(crate) config: Arc<Config>,
    pub(crate) config_manager: ConfigManager,
    pub(crate) environment_manager: Arc<EnvironmentManager>,
    pub(crate) feedback: Feedback,
    pub(crate) log_db: Option<LogDbLayer>,
    pub(crate) state_db: Option<StateDbHandle>,
    pub(crate) config_warnings: Vec<ConfigWarningNotification>,
    pub(crate) session_source: SessionSource,
    pub(crate) auth_manager: Arc<AuthManager>,
    pub(crate) installation_id: String,
    pub(crate) rpc_transport: AppServerRpcTransport,
    pub(crate) remote_control_handle: Option<RemoteControlHandle>,
    pub(crate) plugin_startup_tasks: crate::PluginStartupTasks,
}

impl MessageProcessor {
    /// Create a new `MessageProcessor`, retaining a handle to the outgoing
    /// `Sender` so handlers can enqueue messages to be written to stdout.
    pub(crate) fn new(args: MessageProcessorArgs) -> Self {
        let MessageProcessorArgs {
            outgoing,
            analytics_events_client,
            arg0_paths,
            config,
            config_manager,
            environment_manager,
            feedback,
            log_db,
            state_db,
            config_warnings,
            session_source,
            auth_manager,
            installation_id,
            rpc_transport,
            remote_control_handle,
            plugin_startup_tasks,
        } = args;
        auth_manager.set_external_auth(Arc::new(ExternalAuthRefreshBridge {
            outgoing: outgoing.clone(),
        }));
        let thread_state_manager = ThreadStateManager::new();
        // The thread store is intentionally process-scoped. Config reloads can
        // affect per-thread behavior, but they must not move newly started,
        // resumed, or forked threads to a different persistence backend/root.
        let thread_store = thread_store_from_config(config.as_ref(), state_db.clone());
        let fs_watch_manager = FsWatchManager::new(outgoing.clone());
        let shared_file_watcher = fs_watch_manager.file_watcher();
        let thread_watch_manager =
            crate::thread_status::ThreadWatchManager::new_with_outgoing_and_state_db(
                outgoing.clone(),
                state_db.clone(),
            );
        let plugins_manager = Arc::new(PluginsManager::new_with_restriction_product(
            config.codex_home.to_path_buf(),
            session_source.restriction_product(),
        ));
        let thread_service_plugin_runtime: plugin_service_api::SharedPluginRuntime =
            plugins_manager.clone();
        let workflow_service_slot = std::sync::OnceLock::new();
        let thread_service: Arc<ThreadService> =
            Arc::new_cyclic(|thread_service: &Weak<ThreadService>| {
                let agent_tool_runtime: Weak<dyn tool_service::AgentToolRuntime> =
                    thread_service.clone();
                let workflow_thread_runtime: Weak<dyn workflow::WorkflowThreadRuntime> =
                    thread_service.clone();
                let workflow_service = Arc::new(workflow::WorkflowService::new(
                    config.codex_home.clone(),
                    workflow_thread_runtime,
                ));
                workflow_service_slot
                    .set(Arc::clone(&workflow_service))
                    .unwrap_or_else(|_| panic!("workflow service slot should only be set once"));
                let approval_service = Arc::new(approval_service::ApprovalService);
                let mcp_service = Arc::new(mcp_service::McpService::new(approval_service.clone()));
                let tool_service = Arc::new(tool_service::ToolService::new(
                    approval_service,
                    Arc::new(command_service::CommandService::new()),
                    Arc::new(goal_service::GoalService),
                    mcp_service.clone(),
                    Arc::new(permissions_service::PermissionsService),
                    workflow_service,
                    agent_tool_runtime,
                ));
                let runtime_environment_provider: Arc<dyn ExecEnvironmentProvider> =
                    environment_manager.clone();
                let auth_runtimes = ThreadAuthRuntimes::from_auth_runtime(
                    auth_manager.clone(),
                    model_provider_auth_manager(Some(auth_manager.clone())),
                );
                let file_subscription_host: Weak<dyn FileSubscriptionThreadHost> =
                    thread_service.clone();
                let thread_state_db: Option<SharedStateDbRuntime> = state_db
                    .clone()
                    .map(|state_db| state_db as SharedStateDbRuntime);
                ThreadService::new_with_openai_file_uploader(
                    config.as_ref(),
                    auth_runtimes,
                    session_source.clone(),
                    runtime_environment_provider,
                    thread_extensions(
                        shared_file_watcher,
                        file_subscription_host,
                        thread_watch_manager.clone(),
                    ),
                    Some(analytics_events_client.api_client()),
                    Arc::clone(&thread_store),
                    thread_state_db,
                    Arc::new(thread_store::DefaultLiveThreadFactory),
                    installation_id,
                    Some(app_server_attestation_provider(
                        outgoing.clone(),
                        thread_state_manager.clone(),
                    )),
                    Arc::new(model_service::DefaultModelProviderFactory),
                    Arc::new(code_mode::V8CodeModeRuntimeFactory),
                    Arc::new(command_service::CommandService::new()),
                    Arc::new(approval_service::ApprovalService),
                    Arc::new(goal_service::GoalService),
                    Arc::new(mcp_service::DefaultMcpAuthRuntime),
                    Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
                    Arc::new(openai_files::ReqwestOpenAiFileUploader),
                    Arc::new(permissions_service::StarlarkExecPolicyLoader),
                    Arc::new(model_service::DefaultApiRuntimeFactory::default()),
                    Arc::new(network_proxy::DefaultNetworkProxyRuntimeFactory),
                    Arc::new(sandboxing::SandboxManager::new()),
                    Arc::new(otel::OtelSessionTelemetryFactory),
                    Arc::new(hooks::HooksRuntimeFactory),
                    Arc::new(memory_service::FsMemoryToolDeveloperInstructionsProvider),
                    Arc::new(skill_service::SkillService::new_with_restriction_product(
                        config.codex_home.clone(),
                        config.bundled_skills_enabled(),
                        session_source.restriction_product(),
                    )),
                    thread_service_plugin_runtime.clone(),
                    tool_service,
                    mcp_service,
                )
                .with_terminal_type(user_agent())
            });
        let diagnostics = config.codex_home.join("diagnostics");
        let marker = |name| {
            std::fs::symlink_metadata(diagnostics.join(name))
                .is_ok_and(|metadata| metadata.is_dir())
        };
        let delay = match (
            marker("loaded-thread-count"),
            marker("loaded-thread-count-after-38m"),
        ) {
            (true, false) => Some(Duration::ZERO),
            (false, true) => Some(Duration::from_secs(38 * 60)),
            _ => None,
        };
        if let Some(delay) = delay {
            thread_service.start_native_registry_count_diagnostic(delay);
        }
        let workflow_service = workflow_service_slot
            .into_inner()
            .unwrap_or_else(|| panic!("workflow service should be initialized"));
        plugins_manager.set_plugin_analytics_event_sink(Arc::new(
            AppServerPluginAnalyticsEventSink {
                analytics_events_client: analytics_events_client.clone(),
            },
        ));
        let skill_service = thread_service.skill_service();
        let model_service = thread_service.model_service();
        let skills_watcher = SkillsWatcher::new(Arc::clone(&skill_service), outgoing.clone());

        let pending_thread_unloads = Arc::new(Mutex::new(HashSet::new()));
        let thread_lifecycle_locks = crate::thread_lifecycle_locks::ThreadLifecycleLocks::new();
        let workspace_settings_cache =
            Arc::new(workspace_settings::WorkspaceSettingsCache::default());
        let account_processor = AccountRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            Arc::clone(&model_service),
            Arc::clone(&skill_service),
            Arc::clone(&plugins_manager),
            outgoing.clone(),
            Arc::clone(&config),
            config_manager.clone(),
        );
        let catalog_processor = CatalogRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            Arc::clone(&skill_service),
            Arc::clone(&plugins_manager),
            Arc::clone(&config),
            config_manager.clone(),
            Arc::clone(&environment_manager),
            Arc::clone(&workspace_settings_cache),
        );
        let command_exec_processor = CommandExecRequestProcessor::new(
            arg0_paths.clone(),
            Arc::clone(&config),
            outgoing.clone(),
            Arc::new(sandboxing::SandboxManager::new()),
            Arc::clone(&thread_service),
        );
        let process_exec_processor = ProcessExecRequestProcessor::new(outgoing.clone());
        let feedback_processor = FeedbackRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            session_source,
            Arc::clone(&config),
            feedback,
            log_db,
            state_db.clone(),
        );
        let initialize_processor = InitializeRequestProcessor::new(
            outgoing.clone(),
            analytics_events_client.clone(),
            Arc::clone(&config),
            config_warnings,
            rpc_transport,
        );
        let marketplace_processor = MarketplaceRequestProcessor::new(
            Arc::clone(&config),
            config_manager.clone(),
            Arc::clone(&plugins_manager),
        );
        let mcp_processor = McpRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            outgoing.clone(),
            config_manager.clone(),
            Arc::clone(&environment_manager),
        );
        let plugin_processor = PluginRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            Arc::clone(&model_service),
            Arc::clone(&skill_service),
            Arc::clone(&plugins_manager),
            outgoing.clone(),
            analytics_events_client.clone(),
            config_manager.clone(),
            Arc::clone(&environment_manager),
            Arc::clone(&workspace_settings_cache),
        );
        let remote_control_processor = RemoteControlRequestProcessor::new(remote_control_handle);
        let search_processor = SearchRequestProcessor::new(outgoing.clone());
        let thread_goal_processor = ThreadGoalRequestProcessor::new(
            Arc::clone(&thread_service),
            outgoing.clone(),
            Arc::clone(&config),
            thread_state_manager.clone(),
            state_db.clone(),
        );
        let thread_processor = ThreadRequestProcessor::new(
            Arc::clone(&thread_service),
            outgoing.clone(),
            arg0_paths.clone(),
            Arc::clone(&config),
            config_manager.clone(),
            Arc::clone(&thread_store),
            Arc::clone(&pending_thread_unloads),
            thread_state_manager.clone(),
            thread_watch_manager.clone(),
            thread_lifecycle_locks.clone(),
            thread_goal_processor.clone(),
            state_db.clone(),
            Arc::clone(&skills_watcher),
        );
        {
            let thread_processor = thread_processor.clone();
            tokio::spawn(async move {
                thread_processor
                    .restore_active_event_subscription_threads_on_startup()
                    .await;
            });
        }
        let turn_processor = TurnRequestProcessor::new(
            auth_manager.clone(),
            Arc::clone(&thread_service),
            Arc::clone(&model_service),
            outgoing.clone(),
            analytics_events_client.clone(),
            arg0_paths.clone(),
            Arc::clone(&config),
            config_manager.clone(),
            Arc::clone(&thread_store),
            pending_thread_unloads,
            thread_state_manager.clone(),
            thread_watch_manager,
            thread_lifecycle_locks,
            state_db.clone(),
            Arc::clone(&skills_watcher),
        );
        if matches!(plugin_startup_tasks, crate::PluginStartupTasks::Start) {
            // Keep plugin startup warmups aligned at app-server startup.
            let on_effective_plugins_changed =
                plugin_processor.effective_plugins_changed_callback();
            plugin_service::maybe_start_plugin_startup_tasks_for_config(
                Arc::clone(&plugins_manager),
                Arc::clone(&model_service),
                &config.plugins_config_input(),
                Arc::new(LoginRemotePluginAuthProvider {
                    auth_manager: auth_manager.clone(),
                }),
                Some(on_effective_plugins_changed),
            );
        }
        let config_processor = ConfigRequestProcessor::new(
            outgoing.clone(),
            config_manager.clone(),
            auth_manager,
            thread_service.clone(),
            Arc::clone(&skill_service),
            Arc::clone(&plugins_manager),
            Arc::clone(&workspace_settings_cache),
            analytics_events_client,
        );
        let external_agent_config_processor = ExternalAgentConfigRequestProcessor::new(
            outgoing.clone(),
            Arc::clone(&thread_service),
            Arc::clone(&skill_service),
            Arc::clone(&plugins_manager),
            config_manager.clone(),
            config_processor.clone(),
            arg0_paths,
            config.codex_home.to_path_buf(),
        );
        let environment_processor =
            EnvironmentRequestProcessor::new(Arc::clone(&environment_manager));
        let fs_processor = FsRequestProcessor::new(
            environment_manager.local_environment().get_filesystem(),
            fs_watch_manager,
        );
        let windows_sandbox_processor = WindowsSandboxRequestProcessor::new(
            outgoing.clone(),
            Arc::clone(&config),
            config_manager.clone(),
        );
        let workflow_processor =
            WorkflowRequestProcessor::new(config_manager, outgoing.clone(), workflow_service);

        // Start the app-server's single global MCP push channel, if a push-capable
        // HTTP server is configured. It outlives individual threads so an
        // offline thread can still receive server pushes; each push names its
        // target thread in `_meta.threadId`.
        start_mcp_push_channel(
            Arc::clone(&config),
            Arc::clone(&environment_manager),
            thread_processor.clone(),
        );

        Self {
            outgoing,
            #[cfg(test)]
            turn_ack_test_budget: None,
            account_processor,
            catalog_processor,
            command_exec_processor,
            process_exec_processor,
            config_processor,
            environment_processor,
            external_agent_config_processor,
            feedback_processor,
            fs_processor,
            initialize_processor,
            marketplace_processor,
            mcp_processor,
            plugin_processor,
            remote_control_processor,
            search_processor,
            thread_goal_processor,
            thread_processor,
            turn_processor,
            windows_sandbox_processor,
            workflow_processor,
            thread_state_manager,
            request_serialization_queues: RequestSerializationQueues::default(),
            runtime_shutdown: OnceCell::new(),
        }
    }

    pub(crate) fn clear_runtime_references(&self) {
        self.account_processor.clear_external_auth();
    }

    pub(crate) async fn process_request(
        self: &Arc<Self>,
        connection_id: ConnectionId,
        request: JSONRPCRequest,
        transport: &AppServerTransport,
        session: Arc<ConnectionSessionState>,
    ) {
        let request_method = request.method.as_str();
        tracing::trace!(
            ?connection_id,
            request_id = ?request.id,
            "app-server request: {request_method}"
        );
        let request_id = ConnectionRequestId {
            connection_id,
            request_id: request.id.clone(),
        };
        let request_span =
            crate::app_server_tracing::request_span(&request, transport, connection_id, &session);
        let request_trace = request.trace.as_ref().map(|trace| W3cTraceContext {
            traceparent: trace.traceparent.clone(),
            tracestate: trace.tracestate.clone(),
        });
        let request_context = RequestContext::new(request_id.clone(), request_span, request_trace);
        Self::run_request_with_context(
            Arc::clone(&self.outgoing),
            request_context.clone(),
            async {
                let codex_request = serde_json::to_value(&request)
                    .map_err(|err| invalid_request(format!("Invalid request: {err}")))
                    .and_then(|request_json| {
                        serde_json::from_value::<ClientRequest>(request_json)
                            .map_err(|err| invalid_request(format!("Invalid request: {err}")))
                    });
                let result = match codex_request {
                    Ok(codex_request) => {
                        // Websocket callers finalize outbound readiness in lib.rs after mirroring
                        // session state into outbound state and sending initialize notifications to
                        // this specific connection. Passing `None` avoids marking the connection
                        // ready too early from inside the shared request handler.
                        self.handle_client_request(
                            request_id.clone(),
                            codex_request,
                            Arc::clone(&session),
                            /*outbound_initialized*/ None,
                            matches!(transport, AppServerTransport::Stdio),
                            request_context.clone(),
                        )
                        .await
                    }
                    Err(error) => Err(error),
                };
                if let Err(error) = result {
                    self.outgoing.send_error(request_id.clone(), error).await;
                }
            },
        )
        .await;
    }

    /// Handles a typed request path used by in-process embedders.
    ///
    /// This bypasses JSON request deserialization but keeps identical request
    /// semantics by delegating to `handle_client_request`.
    pub(crate) async fn process_client_request(
        self: &Arc<Self>,
        connection_id: ConnectionId,
        request: ClientRequest,
        session: Arc<ConnectionSessionState>,
        outbound_initialized: &AtomicBool,
    ) {
        let request_id = ConnectionRequestId {
            connection_id,
            request_id: request.id().clone(),
        };
        let request_span =
            crate::app_server_tracing::typed_request_span(&request, connection_id, &session);
        let request_context =
            RequestContext::new(request_id.clone(), request_span, /*parent_trace*/ None);
        tracing::trace!(
            ?connection_id,
            request_id = ?request_id.request_id,
            "app-server typed request"
        );
        Self::run_request_with_context(
            Arc::clone(&self.outgoing),
            request_context.clone(),
            async {
                // In-process clients do not have the websocket transport loop that performs
                // post-initialize bookkeeping, so they still finalize outbound readiness in
                // the shared request handler.
                let result = self
                    .handle_client_request(
                        request_id.clone(),
                        request,
                        Arc::clone(&session),
                        Some(outbound_initialized),
                        false,
                        request_context.clone(),
                    )
                    .await;
                if let Err(error) = result {
                    self.outgoing.send_error(request_id.clone(), error).await;
                }
            },
        )
        .await;
    }

    pub(crate) async fn process_notification(&self, notification: JSONRPCNotification) {
        // Currently, we do not expect to receive any notifications from the
        // client, so we just log them.
        tracing::info!("<- notification: {:?}", notification);
    }

    /// Handles typed notifications from in-process clients.
    pub(crate) async fn process_client_notification(&self, notification: ClientNotification) {
        // Currently, we do not expect to receive any typed notifications from
        // in-process clients, so we just log them.
        tracing::info!("<- typed notification: {:?}", notification);
    }

    async fn run_request_with_context<F>(
        outgoing: Arc<OutgoingMessageSender>,
        request_context: RequestContext,
        request_fut: F,
    ) where
        F: Future<Output = ()>,
    {
        outgoing
            .register_request_context(request_context.clone())
            .await;
        request_fut.instrument(request_context.span()).await;
    }

    pub(crate) fn thread_created_receiver(
        &self,
    ) -> broadcast::Receiver<thread_service_api::ThreadCreatedEvent> {
        self.thread_processor.thread_created_receiver()
    }

    pub(crate) async fn send_initialize_notifications_to_connection(
        &self,
        connection_id: ConnectionId,
    ) {
        self.initialize_processor
            .send_initialize_notifications_to_connection(connection_id)
            .await;
    }

    pub(crate) async fn connection_initialized(
        &self,
        connection_id: ConnectionId,
        request_attestation: bool,
        host_lifecycle_eligible: bool,
    ) {
        self.thread_processor
            .connection_initialized(
                connection_id,
                ConnectionCapabilities {
                    host_lifecycle_eligible,
                    request_attestation,
                    ..Default::default()
                },
            )
            .await;
    }

    pub(crate) async fn send_initialize_notifications(&self) {
        self.initialize_processor
            .send_initialize_notifications()
            .await;
    }

    pub(crate) async fn try_attach_thread_listener(
        &self,
        thread_id: ThreadId,
        connection_ids: Vec<ConnectionId>,
    ) {
        self.thread_processor
            .try_attach_thread_listener(thread_id, connection_ids)
            .await;
    }

    pub(crate) async fn emit_thread_started_notification_to_connections(
        &self,
        thread_id: ThreadId,
        connection_ids: &[ConnectionId],
    ) {
        self.thread_processor
            .emit_thread_started_notification_to_connections(thread_id, connection_ids)
            .await;
    }

    pub(crate) async fn emit_thread_status_changed_notification_to_connections(
        &self,
        thread_id: ThreadId,
        authoritative_status: Option<protocol::protocol::AgentStatus>,
        connection_ids: &[ConnectionId],
    ) {
        self.thread_processor
            .emit_thread_status_changed_notification_to_connections(
                thread_id,
                authoritative_status,
                connection_ids,
            )
            .await;
    }

    pub(crate) async fn emit_thread_live_event_notification_to_connections(
        &self,
        thread_id: ThreadId,
        turn_id: String,
        event: protocol::protocol::EventMsg,
        connection_ids: &[ConnectionId],
    ) {
        self.thread_processor
            .emit_thread_live_event_notification_to_connections(
                thread_id,
                turn_id,
                event,
                connection_ids,
            )
            .await;
    }

    pub(crate) async fn cancel_active_login(&self) {
        self.account_processor.cancel_active_login().await;
    }

    pub(crate) async fn shutdown_runtime(&self) -> Result<(), String> {
        use futures::FutureExt;

        // The transport drains in-flight RPCs before calling this. A Host
        // shutdown RPC may already have completed the same cleanup.
        #[expect(
            clippy::async_yields_async,
            reason = "get_or_init stores the shutdown future once and shares it so every caller awaits the same task; the async block returns that shared future by design"
        )]
        let shutdown = self.runtime_shutdown
            .get_or_init(|| async {
                let processor = self.thread_processor.clone();
                let task = tokio::spawn(async move {
                    processor.clear_all_thread_listeners().await;
                    processor.drain_background_tasks().await;
                    processor.shutdown_threads().await;
                });
                async move { task.await.map_err(|error| error.to_string()) }
                .boxed()
                .shared()
            })
            .await;
        shutdown.clone().await
    }

    pub(crate) async fn connection_closed(
        &self,
        connection_id: ConnectionId,
        session_state: &ConnectionSessionState,
    ) {
        session_state.rpc_gate.shutdown().await;
        self.outgoing.connection_closed(connection_id).await;
        self.fs_processor.connection_closed(connection_id).await;
        self.command_exec_processor
            .connection_closed(connection_id)
            .await;
        self.process_exec_processor
            .connection_closed(connection_id)
            .await;
        self.thread_processor.connection_closed(connection_id).await;
    }

    pub(crate) fn subscribe_running_assistant_turn_count(&self) -> watch::Receiver<usize> {
        self.thread_processor
            .subscribe_running_assistant_turn_count()
    }

    /// Handle a standalone JSON-RPC response originating from the peer.
    pub(crate) async fn process_response(&self, response: JSONRPCResponse) {
        tracing::info!("<- response: {:?}", response);
        let JSONRPCResponse { id, result, .. } = response;
        self.outgoing.notify_client_response(id, result).await
    }

    /// Handle an error object received from the peer.
    pub(crate) async fn process_error(&self, err: JSONRPCError) {
        tracing::error!("<- error: {:?}", err);
        self.outgoing.notify_client_error(err.id, err.error).await;
    }

    async fn handle_client_request(
        self: &Arc<Self>,
        connection_request_id: ConnectionRequestId,
        codex_request: ClientRequest,
        session: Arc<ConnectionSessionState>,
        // `Some(...)` means the caller wants initialize to immediately mark the
        // connection outbound-ready. Websocket JSON-RPC calls pass `None` so
        // lib.rs can deliver connection-scoped initialize notifications first.
        outbound_initialized: Option<&AtomicBool>,
        host_lifecycle_transport_eligible: bool,
        request_context: RequestContext,
    ) -> Result<(), JSONRPCErrorError> {
        let connection_id = connection_request_id.connection_id;
        if let ClientRequest::Initialize { request_id, params } = codex_request {
            let host_lifecycle_eligible = host_lifecycle_transport_eligible
                && params.client_info.name == HOST_LIFECYCLE_CLIENT_NAME;
            let connection_initialized = self
                .initialize_processor
                .initialize(
                    connection_id,
                    request_id,
                    params,
                    &session,
                    outbound_initialized,
                )
                .await?;
            if connection_initialized {
                self.thread_processor
                    .connection_initialized(
                        connection_id,
                        ConnectionCapabilities {
                            host_lifecycle_eligible,
                            request_attestation: session.request_attestation(),
                            ..Default::default()
                        },
                    )
                    .await;
            }
            return Ok(());
        }

        self.dispatch_initialized_client_request(
            connection_request_id,
            codex_request,
            session,
            request_context,
        )
        .await
    }

    async fn dispatch_initialized_client_request(
        self: &Arc<Self>,
        connection_request_id: ConnectionRequestId,
        codex_request: ClientRequest,
        session: Arc<ConnectionSessionState>,
        request_context: RequestContext,
    ) -> Result<(), JSONRPCErrorError> {
        if !session.initialized() {
            return Err(invalid_request("Not initialized"));
        }

        if let Some(reason) = codex_request.experimental_reason()
            && !session.experimental_api_enabled()
        {
            return Err(invalid_request(experimental_required_message(reason)));
        }
        let connection_id = connection_request_id.connection_id;
        self.initialize_processor.track_initialized_request(
            connection_id,
            connection_request_id.request_id.clone(),
            &codex_request,
        );

        let serialization_scope = codex_request.serialization_scope();
        // The ack timing event is rate limited per connection rather than gated
        // by the provider-phase marker, so installed builds still produce
        // evidence when that marker is off. A permanent one-shot allowance
        // would stop emitting evidence for the rest of the process lifetime, so
        // each connection refills a small allowance per time window instead.
        // Failures before the thread/turn is known emit the ack without
        // `thread_id`/`turn_id` (tracing omits a `None` field); consumers must
        // treat that as a normal branch.
        #[cfg(test)]
        let test_budget = self.turn_ack_test_budget.as_ref();
        #[cfg(not(test))]
        let test_budget: Option<&TurnAckBudget> = None;
        let turn_ack_budget = select_turn_ack_budget(test_budget, &session.turn_ack_budget);
        let measure_turn_ack = matches!(&codex_request, ClientRequest::TurnStart { .. })
            && turn_ack_budget.is_some_and(TurnAckBudget::try_acquire);
        let measured_method = match &codex_request {
            ClientRequest::TurnStart { .. } if measure_turn_ack => Some("turn/start"),
            ClientRequest::ThreadRead { .. } => Some("thread/read"),
            ClientRequest::AgentDelete { .. } => Some("agent/delete"),
            ClientRequest::ThreadArchive { .. } => Some("thread/archive"),
            ClientRequest::ThreadList { .. } => Some("thread/list"),
            _ => None,
        };
        let measured_thread_id = match &codex_request {
            ClientRequest::ThreadRead { params, .. } => Some(params.thread_id.as_str()),
            ClientRequest::AgentDelete { params, .. } => Some(params.thread_id.as_str()),
            ClientRequest::ThreadArchive { params, .. } => Some(params.thread_id.as_str()),
            _ => None,
        }.and_then(|id| protocol::ThreadId::from_string(id).ok()).map(|id| id.to_string());
        let queued_at = measured_method.map(|_| std::time::Instant::now());
        let app_server_client_name = session.app_server_client_name().map(str::to_string);
        let client_version = session.client_version().map(str::to_string);
        let error_request_id = connection_request_id.clone();
        let rpc_gate = Arc::clone(&session.rpc_gate);
        let thread_read_info_budget = Arc::clone(&session.thread_read_info_budget);
        let thread_request_info_budget = Arc::clone(&session.thread_request_info_budget);
        let processor = Arc::clone(self);
        let span = request_context.span();
        let request = QueuedInitializedRequest::new(
            rpc_gate,
            async move {
                let handler_started = measured_method
                    .filter(|method| *method != "thread/read")
                    .map(|_| std::time::Instant::now());
                let queue_wait = queued_at.map(|start| start.elapsed()).unwrap_or_default();
                let processor_for_request = Arc::clone(&processor);
                let mut turn_path = "unclassified";
                let mut turn_observation =
                    crate::request_processors::TurnStartObservation::default();
                let result = processor_for_request
                    .handle_initialized_client_request(
                        connection_request_id,
                        codex_request,
                        request_context,
                        app_server_client_name,
                        client_version,
                        queue_wait,
                        &mut turn_path,
                        &mut turn_observation,
                        &thread_read_info_budget,
                    )
                    .await;
                let failed = result.as_ref().copied().unwrap_or(true);
                if let Err(error) = result {
                    processor.outgoing.send_error(error_request_id, error).await;
                }
                // Read emits its own single summary with the internal phases.
                // Completion here is handler/response enqueue, never UI commit.
                if let (Some(method), Some(started)) = (measured_method, handler_started) {
                    let handler_ms = started.elapsed().as_secs_f64() * 1000.0;
                    let queue_wait_ms = queue_wait.as_secs_f64() * 1000.0;
                    if measure_turn_ack {
                        macro_rules! emit_turn_start_completed {
                            ($level:expr) => {
                                tracing::event!(
                                    target: "app_server.performance",
                                    parent: None,
                                    $level,
                                    event = "turn_start_completed", rpc_method = "turn/start",
                                    thread_id = turn_observation.thread_id.as_deref(),
                                    turn_id = turn_observation.turn_id.as_deref(),
                                    turn_path, queue_wait_ms, handler_ms, handler_failed = failed,
                                    total_to_enqueue_attempt_ms = handler_ms + queue_wait_ms,
                                    "turn start handler and response enqueue attempt"
                                );
                            };
                        }
                        if failed {
                            emit_turn_start_completed!(tracing::Level::WARN);
                        } else {
                            emit_turn_start_completed!(tracing::Level::INFO);
                        }
                    } else if failed || handler_ms + queue_wait_ms >= 200.0 {
                        tracing::warn!(
                            target: "app_server.performance",
                            event = "thread_request_completed", rpc_method = method,
                            thread_id = measured_thread_id.as_deref(),
                            queue_wait_ms, handler_ms, failed,
                            total_to_response_enqueue_ms = handler_ms + queue_wait_ms,
                            "slow thread request handler and response enqueue"
                        );
                    } else if thread_request_info_budget.try_acquire() {
                        // Routine INFO is budgeted so repeated list/archive/delete
                        // calls cannot churn a thread's log partition.
                        tracing::info!(
                            target: "app_server.performance",
                            event = "thread_request_completed", rpc_method = method,
                            thread_id = measured_thread_id.as_deref(),
                            queue_wait_ms, handler_ms, failed,
                            total_to_response_enqueue_ms = handler_ms + queue_wait_ms,
                            "thread request handler and response enqueue"
                        );
                    }
                }
            }
            .instrument(span),
        );

        if let Some(scope) = serialization_scope {
            let (key, access) = RequestSerializationQueueKey::from_scope(connection_id, scope);
            self.request_serialization_queues
                .enqueue(key, access, request)
                .await;
        } else {
            tokio::spawn(async move {
                request.run().await;
            });
        }
        Ok(())
    }

    async fn handle_initialized_client_request(
        self: Arc<Self>,
        connection_request_id: ConnectionRequestId,
        codex_request: ClientRequest,
        request_context: RequestContext,
        app_server_client_name: Option<String>,
        client_version: Option<String>,
        queue_wait: Duration,
        turn_path: &mut &'static str,
        turn_observation: &mut crate::request_processors::TurnStartObservation,
        thread_read_info_budget: &ThreadReadInfoBudget,
    ) -> Result<bool, JSONRPCErrorError> {
        let connection_id = connection_request_id.connection_id;
        let request_id = ConnectionRequestId {
            connection_id,
            request_id: codex_request.id().clone(),
        };

        let result: Result<Option<ClientResponsePayload>, JSONRPCErrorError> = match codex_request {
            ClientRequest::Initialize { .. } => {
                panic!("Initialize should be handled before initialized request dispatch");
            }
            ClientRequest::ClientLifecycleRegister { params, .. } => {
                let host_id = params.host_id.trim().to_string();
                if host_id.is_empty() {
                    Err(invalid_request("hostId must not be empty"))
                } else {
                    match self
                        .thread_state_manager
                        .register_host_lifecycle_connection(connection_id)
                        .await
                    {
                        Ok(()) => Ok(Some(
                            ClientLifecycleRegisterResponse {
                                registered: true,
                                host_id,
                                reason: None,
                            }
                            .into(),
                        )),
                        Err(HostLifecycleRegistrationError::AlreadyRegistered(
                            existing_connection_id,
                        )) => Ok(Some(
                            ClientLifecycleRegisterResponse {
                                registered: false,
                                host_id,
                                reason: Some(format!(
                                    "Host lifecycle consumer is already registered on connection {}",
                                    existing_connection_id.0
                                )),
                            }
                            .into(),
                        )),
                        Err(HostLifecycleRegistrationError::Ineligible) => Ok(Some(
                            ClientLifecycleRegisterResponse {
                                registered: false,
                                host_id,
                                reason: Some(
                                    "This connection is not the trusted Electron Host transport."
                                        .to_string(),
                                ),
                            }
                            .into(),
                        )),
                        Err(HostLifecycleRegistrationError::UnknownConnection) => Ok(Some(
                            ClientLifecycleRegisterResponse {
                                registered: false,
                                host_id,
                                reason: Some(
                                    "This connection is not registered with app-server."
                                        .to_string(),
                                ),
                            }
                            .into(),
                        )),
                    }
                }
            }
            ClientRequest::ClientLifecycleShutdown { params, .. } => {
                if self.thread_state_manager.host_lifecycle_connection().await
                    != Some(connection_id)
                {
                    Err(invalid_request(
                        "client/lifecycle/shutdown requires the registered Electron Host connection",
                    ))
                } else {
                    // Shutdown aborts any active turn as `Interrupted` (durably, so
                    // the client can resume it), then tears the runtime down. The
                    // client decides whether to relaunch; the backend does not
                    // distinguish restart from ordinary quit.
                    self.shutdown_runtime()
                        .await
                        .map_err(crate::error_code::internal_error)?;
                    Ok(Some(
                        ClientLifecycleShutdownResponse {
                            shutdown: true,
                            reason: params.reason,
                        }
                        .into(),
                    ))
                }
            }
            ClientRequest::ConfigRead { params, .. } => self
                .config_processor
                .read(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ConfigWorkspaceRead { params, .. } => self
                .config_processor
                .workspace_read(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ConfigWorkspaceWrite { params, .. } => self
                .config_processor
                .workspace_write(params)
                .await
                .map(|response| Some(app_server_protocol::ClientResponsePayload::ConfigWorkspaceWrite(response))),
            ClientRequest::WindowsSandboxReadiness { .. } => self
                .windows_sandbox_processor
                .windows_sandbox_readiness()
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ExternalAgentConfigDetect { params, .. } => self
                .external_agent_config_processor
                .detect(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ExternalAgentConfigImport { params, .. } => self
                .external_agent_config_processor
                .import(request_id.clone(), params)
                .await
                .map(|()| None),
            ClientRequest::ConfigValueWrite { params, .. } => {
                self.config_processor.value_write(params).await.map(Some)
            }
            ClientRequest::ConfigBatchWrite { params, .. } => {
                self.config_processor.batch_write(params).await.map(Some)
            }
            ClientRequest::ExperimentalFeatureEnablementSet { params, .. } => {
                self.config_processor
                    .experimental_feature_enablement_set(request_id.clone(), params)
                    .await
            }
            ClientRequest::RemoteControlEnable { .. } => self
                .remote_control_processor
                .enable()
                .map(|response| Some(response.into())),
            ClientRequest::RemoteControlDisable { .. } => self
                .remote_control_processor
                .disable()
                .map(|response| Some(response.into())),
            ClientRequest::ConfigRequirementsRead { params: _, .. } => self
                .config_processor
                .config_requirements_read()
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowList { params, .. } => self
                .workflow_processor
                .list(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowDescribe { params, .. } => self
                .workflow_processor
                .describe(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowStart { params, .. } => self
                .workflow_processor
                .start(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowStatus { params, .. } => self
                .workflow_processor
                .status(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowResume { params, .. } => self
                .workflow_processor
                .resume(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::WorkflowAbort { params, .. } => self
                .workflow_processor
                .abort(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::EnvironmentAdd { params, .. } => {
                self.environment_processor.environment_add(params).await
            }
            ClientRequest::FsReadFile { params, .. } => self
                .fs_processor
                .read_file(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsWriteFile { params, .. } => self
                .fs_processor
                .write_file(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsCreateDirectory { params, .. } => self
                .fs_processor
                .create_directory(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsGetMetadata { params, .. } => self
                .fs_processor
                .get_metadata(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsReadDirectory { params, .. } => self
                .fs_processor
                .read_directory(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsRemove { params, .. } => self
                .fs_processor
                .remove(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsCopy { params, .. } => self
                .fs_processor
                .copy(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsWatch { params, .. } => self
                .fs_processor
                .watch(connection_id, params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FsUnwatch { params, .. } => self
                .fs_processor
                .unwatch(connection_id, params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ModelProviderCapabilitiesRead { params: _, .. } => self
                .config_processor
                .model_provider_capabilities_read()
                .await
                .map(|response| Some(response.into())),
            ClientRequest::ThreadStart { params, .. } => {
                self.thread_processor
                    .thread_start(
                        request_id.clone(),
                        params,
                        app_server_client_name.clone(),
                        client_version.clone(),
                        request_context,
                    )
                    .await
            }
            ClientRequest::ThreadUnsubscribe { params, .. } => {
                self.thread_processor
                    .thread_unsubscribe(&request_id, params)
                    .await
            }
            ClientRequest::ThreadResume { params, .. } => {
                self.thread_processor
                    .thread_resume(
                        request_id.clone(),
                        params,
                        app_server_client_name.clone(),
                        client_version.clone(),
                    )
                    .await
            }
            ClientRequest::ThreadFork { params, .. } => {
                self.thread_processor
                    .thread_fork(
                        request_id.clone(),
                        params,
                        app_server_client_name.clone(),
                        client_version.clone(),
                    )
                    .await
            }
            ClientRequest::ThreadArchive { params, .. } => {
                self.thread_processor
                    .thread_archive(request_id.clone(), params)
                    .await
            }
            ClientRequest::AgentDelete { params, .. } => {
                self.thread_processor
                    .agent_delete(request_id.clone(), params)
                    .await
            }
            ClientRequest::ThreadIncrementElicitation { params, .. } => {
                self.thread_processor
                    .thread_increment_elicitation(params)
                    .await
            }
            ClientRequest::ThreadDecrementElicitation { params, .. } => {
                self.thread_processor
                    .thread_decrement_elicitation(params)
                    .await
            }
            ClientRequest::ThreadSetName { params, .. } => {
                self.thread_processor
                    .thread_set_name(request_id.clone(), params)
                    .await
            }
            ClientRequest::ThreadGoalSet { params, .. } => {
                self.thread_goal_processor
                    .thread_goal_set(request_id.clone(), params)
                    .await
            }
            ClientRequest::ThreadGoalGet { params, .. } => {
                self.thread_goal_processor.thread_goal_get(params).await
            }
            ClientRequest::ThreadGoalClear { params, .. } => {
                self.thread_goal_processor
                    .thread_goal_clear(request_id.clone(), params)
                    .await
            }
            ClientRequest::ThreadMetadataUpdate { params, .. } => {
                self.thread_processor.thread_metadata_update(params).await
            }
            ClientRequest::ThreadMemoryModeSet { params, .. } => {
                self.thread_processor.thread_memory_mode_set(params).await
            }
            ClientRequest::MemoryReset { .. } => self.thread_processor.memory_reset().await,
            ClientRequest::ThreadUnarchive { params, .. } => {
                self.thread_processor
                    .thread_unarchive(request_id.clone(), params)
                    .await
            }
            ClientRequest::ThreadCompactStart { params, .. } => {
                self.thread_processor
                    .thread_compact_start(&request_id, params)
                    .await
            }
            ClientRequest::ThreadBackgroundTerminalsClean { params, .. } => {
                self.thread_processor
                    .thread_background_terminals_clean(&request_id, params)
                    .await
            }
            ClientRequest::ThreadRollback { params, .. } => {
                self.thread_processor
                    .thread_rollback(&request_id, params)
                    .await
            }
            ClientRequest::ThreadList { params, .. } => {
                self.thread_processor.thread_list(params).await
            }
            ClientRequest::ThreadLoadedList { params, .. } => {
                self.thread_processor.thread_loaded_list(params).await
            }
            ClientRequest::ThreadRead { params, .. } => {
                self.thread_processor
                    .thread_read(
                        params,
                        connection_id,
                        queue_wait,
                        thread_read_info_budget,
                    )
                    .await
            }
            ClientRequest::ThreadRunConfigSet { params, .. } => {
                self.thread_processor.thread_run_config_set(params).await
            }
            ClientRequest::ThreadTurnsList { params, .. } => {
                self.thread_processor.thread_turns_list(params).await
            }
            ClientRequest::ThreadTurnsItemsList { params, .. } => {
                self.thread_processor.thread_turns_items_list(params).await
            }
            ClientRequest::ThreadShellCommand { params, .. } => {
                self.thread_processor
                    .thread_shell_command(&request_id, params)
                    .await
            }
            ClientRequest::ThreadApproveGuardianDeniedAction { params, .. } => {
                self.thread_processor
                    .thread_approve_guardian_denied_action(&request_id, params)
                    .await
            }
            ClientRequest::SkillsList { params, .. } => {
                self.catalog_processor.skills_list(params).await
            }
            ClientRequest::HooksList { params, .. } => {
                self.catalog_processor.hooks_list(params).await
            }
            ClientRequest::MarketplaceAdd { params, .. } => {
                self.marketplace_processor.marketplace_add(params).await
            }
            ClientRequest::MarketplaceRemove { params, .. } => {
                self.marketplace_processor.marketplace_remove(params).await
            }
            ClientRequest::MarketplaceUpgrade { params, .. } => {
                self.marketplace_processor.marketplace_upgrade(params).await
            }
            ClientRequest::PluginList { params, .. } => {
                self.plugin_processor.plugin_list(params).await
            }
            ClientRequest::PluginRead { params, .. } => {
                self.plugin_processor.plugin_read(params).await
            }
            ClientRequest::PluginSkillRead { params, .. } => {
                self.plugin_processor.plugin_skill_read(params).await
            }
            ClientRequest::PluginShareSave { params, .. } => {
                self.plugin_processor.plugin_share_save(params).await
            }
            ClientRequest::PluginShareUpdateTargets { params, .. } => {
                self.plugin_processor
                    .plugin_share_update_targets(params)
                    .await
            }
            ClientRequest::PluginShareList { params, .. } => {
                self.plugin_processor.plugin_share_list(params).await
            }
            ClientRequest::PluginShareCheckout { params, .. } => {
                self.plugin_processor.plugin_share_checkout(params).await
            }
            ClientRequest::PluginShareDelete { params, .. } => {
                self.plugin_processor.plugin_share_delete(params).await
            }
            ClientRequest::AppsList { params, .. } => {
                // The host-owned `codex_apps` MCP server was removed (62b5e939),
                // so no apps/connectors are ever available. Keep the RPC for
                // protocol compatibility and return an empty page.
                let _ = params;
                Ok(Some(
                    app_server_protocol::AppsListResponse {
                        data: Vec::new(),
                        next_cursor: None,
                    }
                    .into(),
                ))
            }
            ClientRequest::SkillsConfigWrite { params, .. } => {
                self.catalog_processor.skills_config_write(params).await
            }
            ClientRequest::PluginInstall { params, .. } => {
                self.plugin_processor.plugin_install(params).await
            }
            ClientRequest::PluginUninstall { params, .. } => {
                self.plugin_processor.plugin_uninstall(params).await
            }
            ClientRequest::ModelList { params, .. } => {
                self.catalog_processor.model_list(params).await
            }
            ClientRequest::AgentTypeList { params, .. } => {
                self.catalog_processor.agent_type_list(params).await
            }
            ClientRequest::ThreadProviderList { params, .. } => {
                self.catalog_processor.thread_provider_list(params).await
            }
            ClientRequest::ExperimentalFeatureList { params, .. } => {
                self.catalog_processor
                    .experimental_feature_list(params)
                    .await
            }
            ClientRequest::CollaborationModeList { params, .. } => {
                self.catalog_processor.collaboration_mode_list(params).await
            }
            ClientRequest::MockExperimentalMethod { params, .. } => {
                self.catalog_processor
                    .mock_experimental_method(params)
                    .await
            }
            ClientRequest::TurnStart { params, .. } => {
                self.turn_processor
                    .turn_start(
                        request_id.clone(),
                        params,
                        app_server_client_name.clone(),
                        client_version.clone(),
                        turn_path,
                        turn_observation,
                    )
                    .await
            }
            ClientRequest::ThreadClientRecoveryRecord { params, .. } => {
                self.turn_processor
                    .thread_client_recovery_record(&request_id, params)
                    .await
            }
            ClientRequest::TurnSteer { params, .. } => {
                self.turn_processor.turn_steer(&request_id, params).await
            }
            ClientRequest::TurnInterrupt { params, .. } => {
                self.turn_processor
                    .turn_interrupt(&request_id, params)
                    .await
            }
            ClientRequest::ReviewStart { params, .. } => {
                self.turn_processor.review_start(&request_id, params).await
            }
            ClientRequest::McpServerOauthLogin { params, .. } => {
                self.mcp_processor.mcp_server_oauth_login(params).await
            }
            ClientRequest::McpServerRefresh { params, .. } => {
                self.mcp_processor.mcp_server_refresh(params).await
            }
            ClientRequest::McpServerStatusList { params, .. } => {
                self.mcp_processor
                    .mcp_server_status_list(&request_id, params)
                    .await
            }
            ClientRequest::McpResourceRead { params, .. } => {
                self.mcp_processor
                    .mcp_resource_read(&request_id, params)
                    .await
            }
            ClientRequest::McpServerToolCall { params, .. } => {
                self.mcp_processor
                    .mcp_server_tool_call(&request_id, params)
                    .await
            }
            ClientRequest::WindowsSandboxSetupStart { params, .. } => {
                self.windows_sandbox_processor
                    .windows_sandbox_setup_start(&request_id, params)
                    .await
            }
            ClientRequest::LoginAccount { params, .. } => {
                self.account_processor
                    .login_account(request_id.clone(), params)
                    .await
            }
            ClientRequest::LogoutAccount { .. } => {
                self.account_processor
                    .logout_account(request_id.clone())
                    .await
            }
            ClientRequest::CancelLoginAccount { params, .. } => {
                self.account_processor.cancel_login_account(params).await
            }
            ClientRequest::GetAccount { params, .. } => {
                self.account_processor.get_account(params).await
            }
            ClientRequest::GetAccountRateLimits { .. } => {
                self.account_processor.get_account_rate_limits().await
            }
            ClientRequest::SendAddCreditsNudgeEmail { params, .. } => {
                self.account_processor
                    .send_add_credits_nudge_email(params)
                    .await
            }
            ClientRequest::FuzzyFileSearch { params, .. } => self
                .search_processor
                .fuzzy_file_search(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FuzzyFileSearchSessionStart { params, .. } => self
                .search_processor
                .fuzzy_file_search_session_start_response(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FuzzyFileSearchSessionUpdate { params, .. } => self
                .search_processor
                .fuzzy_file_search_session_update_response(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::FuzzyFileSearchSessionStop { params, .. } => self
                .search_processor
                .fuzzy_file_search_session_stop(params)
                .await
                .map(|response| Some(response.into())),
            ClientRequest::OneOffCommandExec { params, .. } => {
                self.command_exec_processor
                    .one_off_command_exec(&request_id, params)
                    .await
            }
            ClientRequest::CommandExecWrite { params, .. } => {
                self.command_exec_processor
                    .command_exec_write(request_id.clone(), params)
                    .await
            }
            ClientRequest::CommandExecResize { params, .. } => {
                self.command_exec_processor
                    .command_exec_resize(request_id.clone(), params)
                    .await
            }
            ClientRequest::CommandExecTerminate { params, .. } => {
                self.command_exec_processor
                    .command_exec_terminate(request_id.clone(), params)
                    .await
            }
            ClientRequest::TerminalSessionList { params, .. } => {
                self.command_exec_processor
                    .terminal_session_list(request_id.clone(), params)
                    .await
            }
            ClientRequest::TerminalSessionWrite { params, .. } => {
                self.command_exec_processor
                    .terminal_session_write(request_id.clone(), params)
                    .await
            }
            ClientRequest::TerminalSessionResize { params, .. } => {
                self.command_exec_processor
                    .terminal_session_resize(request_id.clone(), params)
                    .await
            }
            ClientRequest::TerminalPreferredSizeUpdate { params, .. } => {
                self.command_exec_processor
                    .terminal_preferred_size_update(params)
                    .await
            }
            ClientRequest::TerminalSessionTerminate { params, .. } => {
                self.command_exec_processor
                    .terminal_session_terminate(request_id.clone(), params)
                    .await
            }
            ClientRequest::ProcessSpawn { params, .. } => self
                .process_exec_processor
                .process_spawn(request_id.clone(), params)
                .await
                .map(|()| None),
            ClientRequest::ProcessWriteStdin { params, .. } => {
                self.process_exec_processor
                    .process_write_stdin(request_id.clone(), params)
                    .await
            }
            ClientRequest::ProcessKill { params, .. } => {
                self.process_exec_processor
                    .process_kill(request_id.clone(), params)
                    .await
            }
            ClientRequest::ProcessResizePty { params, .. } => {
                self.process_exec_processor
                    .process_resize_pty(request_id.clone(), params)
                    .await
            }
            ClientRequest::FeedbackUpload { params, .. } => {
                self.feedback_processor.feedback_upload(params).await
            }
        };

        let failed = result.is_err();
        match result {
            Ok(Some(response)) => {
                self.outgoing
                    .send_response_as(request_id.clone(), response)
                    .await;
            }
            Ok(None) => {}
            Err(error) => {
                self.outgoing.send_error(request_id.clone(), error).await;
            }
        }
        // The business error has already been sent above. Return only its
        // outcome to the diagnostic caller, without sending it a second time.
        Ok(failed)
    }
}

#[cfg(test)]
#[path = "message_processor_tracing_tests.rs"]
mod message_processor_tracing_tests;

#[cfg(test)]
mod host_lifecycle_eligibility_tests {
    use super::*;

    #[test]
    fn only_electron_stdio_connection_is_host_lifecycle_eligible() {
        assert!(is_host_lifecycle_connection(
            &AppServerTransport::Stdio,
            Some(HOST_LIFECYCLE_CLIENT_NAME),
        ));
        assert!(!is_host_lifecycle_connection(
            &AppServerTransport::Stdio,
            Some("other-client"),
        ));
        assert!(!is_host_lifecycle_connection(
            &AppServerTransport::WebSocket {
                bind_address: "127.0.0.1:0".parse().expect("socket address"),
            },
            Some(HOST_LIFECYCLE_CLIENT_NAME),
        ));
    }
}

#[cfg(test)]
mod external_auth_refresh_error_classification_tests {
    use super::*;

    #[test]
    fn transport_failures_remain_transient() {
        let error = external_auth_refresh_transport_error("channel closed".to_string());

        let ExternalAuthRefreshError::Transient(error) = error else {
            panic!("expected transient external auth refresh error");
        };
        assert_eq!(error.to_string(), "channel closed");
    }

    #[test]
    fn client_and_protocol_failures_are_permanent() {
        let error = external_auth_refresh_protocol_error("client rejected refresh".to_string());

        let ExternalAuthRefreshError::Permanent(error) = error else {
            panic!("expected permanent external auth refresh error");
        };
        assert_eq!(
            error.reason,
            login::auth::RefreshTokenFailedReason::Other
        );
        assert_eq!(error.to_string(), "client rejected refresh");
    }
}

#[cfg(test)]
mod turn_ack_budget_tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn budget_keeps_emitting_past_a_single_process_wide_allotment() {
        // A window long enough that scheduler jitter cannot roll it over mid
        // test, yet short enough to keep the test fast.
        let budget = TurnAckBudget::with_window(/*per_window*/ 256, Duration::from_secs(2));
        for _ in 0..256 {
            assert!(budget.try_acquire(), "each of the first 256 turns is measured");
        }
        // The current window is exhausted.
        assert!(!budget.try_acquire(), "window budget is spent before rollover");

        // Roll the window over explicitly rather than sleeping, so the test
        // cannot flake on a loaded machine.
        *budget
            .inner
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) =
            (std::time::Instant::now() - Duration::from_secs(3), 0);
        assert!(
            budget.try_acquire(),
            "a new window must refill the allowance so evidence survives long runs"
        );
    }

    #[test]
    fn each_connection_owns_its_own_budget() {
        // `ConnectionSessionState::new` is the only production constructor, so
        // assert the wiring there rather than on two hand-built budgets.
        let mut busy = ConnectionSessionState::new();
        // One slot, so a shared process-wide budget would fail the idle check.
        busy.turn_ack_budget =
            TurnAckBudget::with_window(/*per_window*/ 1, Duration::from_secs(3600));
        let idle = ConnectionSessionState::new();

        assert!(
            busy.turn_ack_budget.try_acquire(),
            "busy connection spends a slot from its own budget"
        );
        assert!(
            !busy.turn_ack_budget.try_acquire(),
            "the busy connection's own allowance is now spent"
        );
        assert!(
            !std::ptr::eq(&busy.turn_ack_budget, &idle.turn_ack_budget),
            "connections must not share one process-wide budget"
        );
        assert!(
            idle.turn_ack_budget.try_acquire(),
            "an exhausted connection must not starve another connection's budget"
        );
    }

    #[test]
    fn test_budget_wins_and_production_always_uses_the_connection_budget() {
        let connection_budget = TurnAckBudget::default_windowed();
        let test_budget = TurnAckBudget::for_test(1);

        // An explicit test budget must win; the ack tests rely on forcing
        // exactly one measured turn.
        assert!(
            std::ptr::eq(
                select_turn_ack_budget(Some(&test_budget), &connection_budget)
                    .expect("test budget is selected"),
                &test_budget,
            )
        );

        // Ack timing must not depend on the provider-phase marker, so the
        // connection budget is selected even when that marker is off.
        assert!(
            std::ptr::eq(
                select_turn_ack_budget(None, &connection_budget)
                    .expect("connection budget is always selected"),
                &connection_budget,
            )
        );
    }

    #[test]
    fn dispatch_uses_the_connections_own_budget() {
        // Mirror the production selection: no test budget, so the budget must
        // come from the connection that served the request.
        let mut busy = ConnectionSessionState::new();
        busy.turn_ack_budget = TurnAckBudget::with_window(/*per_window*/ 1, Duration::from_secs(3600));
        let idle = ConnectionSessionState::new();

        let busy_budget =
            select_turn_ack_budget(None, &busy.turn_ack_budget).expect("selects");
        assert!(
            std::ptr::eq(busy_budget, &busy.turn_ack_budget),
            "dispatch must use the serving connection's budget, not a shared one"
        );
        assert!(busy_budget.try_acquire(), "busy connection spends its only slot");
        assert!(
            !select_turn_ack_budget(None, &busy.turn_ack_budget)
                .expect("selects")
                .try_acquire(),
            "the same connection is now exhausted"
        );
        assert!(
            select_turn_ack_budget(None, &idle.turn_ack_budget)
                .expect("selects")
                .try_acquire(),
            "another connection still has its own allowance"
        );
    }

    #[test]
    fn thread_read_info_budget_truncates_routine_reads_but_never_slow_or_failed_ones() {
        // A tiny allowance stands in for one connection's window.
        let budget = ThreadReadInfoBudget::new(/*per_window*/ 2, Duration::from_secs(3600));

        let mut routine_info = 0;
        let mut must_warn = 0;
        for i in 0..12 {
            let (total_ms, failed) = match i % 3 {
                0 => (250.0, false),
                1 => (10.0, true),
                _ => (10.0, false),
            };
            let budget_allows_info = !failed && total_ms < 200.0 && budget.try_acquire();
            match thread_read_log_level(total_ms, failed, budget_allows_info) {
                Some(tracing::Level::INFO) => routine_info += 1,
                Some(tracing::Level::WARN) => must_warn += 1,
                other => assert_eq!(other, None, "only INFO may be dropped"),
            }
        }

        assert_eq!(routine_info, 2, "routine INFO must stop at the window budget");
        assert_eq!(must_warn, 8, "slow and failed reads must always reach the log");
    }
}
