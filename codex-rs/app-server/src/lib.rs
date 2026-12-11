#![deny(clippy::print_stdout, clippy::print_stderr)]

use arg0::Arg0DispatchPaths;
use config_types::ConfigLayerSource;
use login::AuthManager;
use utils_cli::CliConfigOverrides;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigLoadError;
use config_service::LoaderOverrides;
use config_service::LocalConfigLayerLoader;
use config_service::NoopThreadConfigLoader;
use config_service::RemoteThreadConfigLoader;
use config_service::TextRange as CoreTextRange;
use config_service::ThreadConfigLoader;
use std::collections::HashMap;
use std::collections::HashSet;
use std::io::ErrorKind;
use std::io::Result as IoResult;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::AtomicBool;
use thread_service::config::Config;
use thread_service::config::ConfigBuilder;
use thread_service::resolve_installation_id;
use thread_service_api::ThreadCreatedEvent;

use crate::analytics_utils::analytics_events_client_from_config;
use crate::config_manager::ConfigManager;
use crate::message_processor::MessageProcessor;
use crate::message_processor::MessageProcessorArgs;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::OutgoingEnvelope;
use crate::outgoing_message::OutgoingMessageSender;
use crate::outgoing_message::QueuedOutgoingMessage;
use crate::transport::CHANNEL_CAPACITY;
use crate::transport::ConnectionState;
use crate::transport::OutboundConnectionState;
use crate::transport::RemoteControlStartConfig;
use crate::transport::TransportEvent;
use crate::transport::auth::policy_from_settings;
use crate::transport::route_outgoing_envelope;
use crate::transport::start_control_socket_acceptor;
use crate::transport::start_remote_control;
use crate::transport::start_stdio_connection;
use crate::transport::start_websocket_acceptor;
use app_server_protocol::ConfigWarningNotification;
use app_server_protocol::JSONRPCMessage;
use app_server_protocol::RemoteControlStatusChangedNotification;
use app_server_protocol::ServerNotification;
use app_server_protocol::TextPosition as AppTextPosition;
use app_server_protocol::TextRange as AppTextRange;
use analytics::AppServerRpcTransport;
use exec_server::EnvironmentManager;
use feedback::Feedback;
use exec_server_api::ExecServerRuntimePaths;
use permissions_service::ExecPolicyError;
use permissions_service::check_execpolicy_for_warnings;
use protocol::protocol::SessionSource;
use rollout::state_db as rollout_state_db;
use state::log_db;
use thread_service::config::find_codex_home;
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;
use tracing::Level;
use tracing::error;
use tracing::info;
use tracing::warn;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::Layer;
use tracing_subscriber::filter::Targets;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::registry::Registry;
use tracing_subscriber::util::SubscriberInitExt;

pub(crate) fn config_builder() -> ConfigBuilder {
    ConfigBuilder::default().config_layer_loader(Arc::new(LocalConfigLayerLoader::default()))
}

/// Targets persisted into the log database.
///
/// `app_server.performance` carries the opt-in turn/start and `thread/read`
/// timings at INFO. `codex_otel.trace_safe.phase` carries the opt-in provider
/// phase diagnostics at INFO; those events are only emitted when the
/// `provider-phase-trace` marker is present, so admitting the target at INFO
/// keeps diagnostics visible without adding routine chatter.
///
/// `codex_otel.trace_safe.payload_capacity` carries the one-shot payload
/// capacity sample at INFO. It is gated by the same `ProviderPhase` opt-in and
/// capped per owner, so the target only appears under the phase-trace marker.
/// `app_server.restart_recovery` carries the `self_marker` decision at INFO on
/// the normal `eligible` path; the `ambiguous` (multiple `/self` markers)
/// anomaly stays WARN. Both are rare, bounded events, not routine request
/// chatter, so admitting them at INFO keeps the signal visible.
///
/// Everything else stays WARN so the log DB does not grow from ordinary
/// request chatter.
pub(crate) fn log_db_targets() -> Targets {
    Targets::new()
        .with_default(Level::WARN)
        .with_target("app_server.performance", Level::INFO)
        .with_target("codex_otel.trace_safe.phase", Level::INFO)
        .with_target("codex_otel.trace_safe.payload_capacity", Level::INFO)
        .with_target("app_server.restart_recovery", Level::INFO)
}

mod analytics_utils;
mod app_server_tracing;
mod attestation;
mod bespoke_event_handling;
mod chatgpt_config;
mod cloud_config;
mod command_exec;
mod config;
mod config_manager;
mod config_manager_service;
mod connection_rpc_gate;
mod dynamic_tools;
mod error_code;
mod extensions;
mod filters;
mod fs_watch;
mod fuzzy_file_search;
pub mod in_process;
mod live_thread_runtime;
mod mcp_refresh;
mod mcp_push_channel;
mod memory_service_wiring;
mod message_processor;
mod models;
mod outgoing_message;
mod request_processors;
mod request_serialization;
mod server_request_error;
mod skills_watcher;
mod thread_lifecycle_locks;
mod thread_state;
mod thread_status;
mod thread_store_factory;
mod transport;

pub use crate::error_code::INPUT_TOO_LARGE_ERROR_CODE;
pub use crate::error_code::INVALID_PARAMS_ERROR_CODE;
pub use crate::transport::AppServerTransport;
pub use crate::transport::app_server_control_socket_path;
pub use crate::transport::auth::AppServerWebsocketAuthArgs;
pub use crate::transport::auth::AppServerWebsocketAuthSettings;
pub use crate::transport::auth::WebsocketAuthCliMode;

const LOG_FORMAT_ENV_VAR: &str = "LOG_FORMAT";
const OTEL_SERVICE_NAME: &str = "app-server";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LogFormat {
    Default,
    Json,
}

type StderrLogLayer = Box<dyn Layer<Registry> + Send + Sync + 'static>;

fn configured_thread_config_loader(config: &Config) -> Arc<dyn ThreadConfigLoader> {
    match config.experimental_thread_config_endpoint.as_deref() {
        Some(endpoint) => Arc::new(RemoteThreadConfigLoader::new(endpoint)),
        None => Arc::new(NoopThreadConfigLoader),
    }
}

/// Control-plane messages from the processor/transport side to the outbound router task.
///
/// `run_main_with_transport_options` uses two loops/tasks:
/// - processor loop: handles incoming JSON-RPC and request dispatch
/// - outbound loop: performs potentially slow writes to per-connection writers
///
/// `OutboundControlEvent` keeps those loops coordinated without sharing mutable
/// connection state directly. In particular, the outbound loop needs to know
/// when a connection opens/closes so it can route messages correctly.
enum OutboundControlEvent {
    /// Register a new writer for an opened connection.
    Opened {
        connection_id: ConnectionId,
        writer: mpsc::Sender<QueuedOutgoingMessage>,
        disconnect_sender: Option<CancellationToken>,
        initialized: Arc<AtomicBool>,
        experimental_api_enabled: Arc<AtomicBool>,
        opted_out_notification_methods: Arc<RwLock<HashSet<String>>>,
    },
    /// Remove state for a closed/disconnected connection.
    Closed { connection_id: ConnectionId },
    /// Disconnect all connection-oriented clients during graceful restart.
    DisconnectAll,
}

#[derive(Default)]
struct ShutdownState {
    /// A shutdown signal has been observed. The first signal runs the same
    /// durable shutdown as `client/lifecycle/shutdown`; we never wait for a
    /// running turn to finish (that would race the supervisor's SIGKILL).
    requested: bool,
    /// A second forceable signal arrived: skip the graceful teardown and exit
    /// immediately.
    forced: bool,
}

enum ShutdownAction {
    /// Nothing to do yet.
    Noop,
    /// Run the graceful shutdown (abort active turns as `Interrupted`, then
    /// tear down) and then exit.
    Finish,
}

#[derive(Clone, Copy)]
enum ShutdownSignal {
    Forceable,
    #[cfg(unix)]
    GracefulOnly,
}

async fn shutdown_signal() -> IoResult<ShutdownSignal> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::SignalKind;
        use tokio::signal::unix::signal;

        let mut term = signal(SignalKind::terminate())?;
        let mut hangup = signal(SignalKind::hangup())?;
        tokio::select! {
            ctrl_c_result = tokio::signal::ctrl_c() => ctrl_c_result.map(|_| ShutdownSignal::Forceable),
            _ = term.recv() => Ok(ShutdownSignal::Forceable),
            _ = hangup.recv() => Ok(ShutdownSignal::GracefulOnly),
        }
    }

    #[cfg(not(unix))]
    {
        tokio::signal::ctrl_c()
            .await
            .map(|_| ShutdownSignal::Forceable)
    }
}

impl ShutdownState {
    fn forced(&self) -> bool {
        self.forced
    }

    /// Record an observed signal and decide what the main loop should do.
    ///
    /// The first signal requests an immediate graceful shutdown that mirrors
    /// `client/lifecycle/shutdown`: active turns are aborted as `Interrupted`
    /// (durably, so a relaunch can resume them) and then the runtime tears
    /// down. A second forceable signal escalates to a hard exit.
    fn on_signal(
        &mut self,
        signal: ShutdownSignal,
        connection_count: usize,
        running_turn_count: usize,
    ) -> ShutdownAction {
        if self.requested {
            if matches!(signal, ShutdownSignal::Forceable) {
                self.forced = true;
                info!(
                    "received second shutdown signal; forcing exit with {running_turn_count} running assistant turn(s) and {connection_count} connection(s)"
                );
                return ShutdownAction::Finish;
            }
            return ShutdownAction::Noop;
        }

        self.requested = true;
        info!(
            "received shutdown signal; aborting {running_turn_count} running assistant turn(s) as Interrupted and shutting down (connections={connection_count})"
        );
        ShutdownAction::Finish
    }
}

fn config_warning_from_error(
    summary: impl Into<String>,
    err: &std::io::Error,
) -> ConfigWarningNotification {
    let (path, range) = match config_error_location(err) {
        Some((path, range)) => (Some(path), Some(range)),
        None => (None, None),
    };
    ConfigWarningNotification {
        summary: summary.into(),
        details: Some(err.to_string()),
        path,
        range,
    }
}

fn config_error_location(err: &std::io::Error) -> Option<(String, AppTextRange)> {
    err.get_ref()
        .and_then(|err| err.downcast_ref::<ConfigLoadError>())
        .map(|err| {
            let config_error = err.config_error();
            (
                config_error.path.to_string_lossy().to_string(),
                app_text_range(&config_error.range),
            )
        })
}

fn exec_policy_warning_location(err: &ExecPolicyError) -> (Option<String>, Option<AppTextRange>) {
    match err {
        ExecPolicyError::ParsePolicy { path, source } => {
            if let Some(location) = source.location() {
                let range = AppTextRange {
                    start: AppTextPosition {
                        line: location.range.start.line,
                        column: location.range.start.column,
                    },
                    end: AppTextPosition {
                        line: location.range.end.line,
                        column: location.range.end.column,
                    },
                };
                return (Some(location.path), Some(range));
            }
            (Some(path.clone()), None)
        }
        _ => (None, None),
    }
}

fn app_text_range(range: &CoreTextRange) -> AppTextRange {
    AppTextRange {
        start: AppTextPosition {
            line: range.start.line,
            column: range.start.column,
        },
        end: AppTextPosition {
            line: range.end.line,
            column: range.end.column,
        },
    }
}

fn project_config_warning(config: &Config) -> Option<ConfigWarningNotification> {
    let mut disabled_folders = Vec::new();

    for layer in config.config_layer_stack.get_layers(
        ConfigLayerStackOrdering::LowestPrecedenceFirst,
        /*include_disabled*/ true,
    ) {
        let ConfigLayerSource::Project { dot_codex_folder } = &layer.name else {
            continue;
        };
        let Some(disabled_reason) = &layer.disabled_reason else {
            continue;
        };
        disabled_folders.push((
            dot_codex_folder.as_path().display().to_string(),
            disabled_reason.clone(),
        ));
    }

    if disabled_folders.is_empty() {
        return None;
    }

    let mut message = concat!(
        "Project-local config, hooks, and exec policies are disabled in the following folders ",
        "until the project is trusted, but skills still load.\n",
    )
    .to_string();
    for (index, (folder, reason)) in disabled_folders.iter().enumerate() {
        let display_index = index + 1;
        message.push_str(&format!("    {display_index}. {folder}\n"));
        message.push_str(&format!("       {reason}\n"));
    }

    Some(ConfigWarningNotification {
        summary: message,
        details: None,
        path: None,
        range: None,
    })
}

impl LogFormat {
    fn from_env_value(value: Option<&str>) -> Self {
        match value.map(str::trim).map(str::to_ascii_lowercase) {
            Some(value) if value == "json" => Self::Json,
            _ => Self::Default,
        }
    }
}

fn log_format_from_env() -> LogFormat {
    let value = std::env::var(LOG_FORMAT_ENV_VAR).ok();
    LogFormat::from_env_value(value.as_deref())
}

pub async fn run_main(
    arg0_paths: Arg0DispatchPaths,
    cli_config_overrides: CliConfigOverrides,
    loader_overrides: LoaderOverrides,
    strict_config: bool,
    default_analytics_enabled: bool,
) -> IoResult<()> {
    run_main_with_transport_options(
        arg0_paths,
        cli_config_overrides,
        loader_overrides,
        strict_config,
        default_analytics_enabled,
        AppServerTransport::Stdio,
        Vec::new(),
        SessionSource::VSCode,
        AppServerWebsocketAuthSettings::default(),
        AppServerRuntimeOptions::default(),
    )
    .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PluginStartupTasks {
    Start,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppServerRuntimeOptions {
    pub plugin_startup_tasks: PluginStartupTasks,
    pub remote_control_enabled: bool,
}

impl Default for AppServerRuntimeOptions {
    fn default() -> Self {
        Self {
            plugin_startup_tasks: PluginStartupTasks::Start,
            remote_control_enabled: false,
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub async fn run_main_with_transport_options(
    arg0_paths: Arg0DispatchPaths,
    cli_config_overrides: CliConfigOverrides,
    loader_overrides: LoaderOverrides,
    strict_config: bool,
    default_analytics_enabled: bool,
    transport: AppServerTransport,
    additional_transports: Vec<AppServerTransport>,
    session_source: SessionSource,
    auth: AppServerWebsocketAuthSettings,
    runtime_options: AppServerRuntimeOptions,
) -> IoResult<()> {
    let (transport_event_tx, mut transport_event_rx) =
        mpsc::channel::<TransportEvent>(CHANNEL_CAPACITY);
    let (outgoing_tx, mut outgoing_rx) = mpsc::channel::<OutgoingEnvelope>(CHANNEL_CAPACITY);
    let (outbound_control_tx, mut outbound_control_rx) =
        mpsc::channel::<OutboundControlEvent>(CHANNEL_CAPACITY);

    // Parse CLI overrides once and derive the base Config eagerly so later
    // components do not need to work with raw TOML values.
    let cli_kv_overrides = cli_config_overrides.parse_overrides().map_err(|e| {
        std::io::Error::new(
            ErrorKind::InvalidInput,
            format!("error parsing -c overrides: {e}"),
        )
    })?;
    let codex_home = find_codex_home()?;
    // Cloud sandboxes start from an empty MORPHEUS_HOME; seed the instance
    // defaults (inter-agent tools off) before config is loaded. Failing to
    // write them is fatal: silently continuing would start an instance with
    // inter-agent tools enabled, which cloud instances must not have.
    cloud_config::seed_cloud_config(codex_home.as_path()).map_err(|err| {
        std::io::Error::new(
            ErrorKind::Other,
            format!("failed to seed cloud config: {err}"),
        )
    })?;
    let local_runtime_paths = ExecServerRuntimePaths::from_optional_paths(
        arg0_paths.codex_self_exe.clone(),
        arg0_paths.codex_linux_sandbox_exe.clone(),
    )?;
    let environment_manager = if loader_overrides.ignore_user_config {
        EnvironmentManager::from_env(local_runtime_paths).await
    } else {
        EnvironmentManager::from_codex_home(codex_home.clone(), local_runtime_paths).await
    }
    .map(Arc::new)
    .map_err(std::io::Error::other)?;
    let config_manager = ConfigManager::new(
        codex_home.to_path_buf(),
        cli_kv_overrides.clone(),
        loader_overrides,
        strict_config,
        Default::default(),
        arg0_paths.clone(),
        Arc::new(NoopThreadConfigLoader),
    );
    // One `AuthManager` per process. It owns the refresh lock and the
    // permanent-refresh-failure cache, so every subsystem that can trigger a
    // token refresh (cloud requirements, the main processor, analytics) must
    // share this exact instance. Separate instances would each hold their own
    // lock and failure cache, letting them race a one-time-rotating refresh
    // token against the same server and burn it ("refresh token was already
    // used"). It is created below from the first successfully loaded config and
    // reused everywhere else in this function.
    let mut shared_auth_manager: Option<Arc<AuthManager>> = None;
    match config_manager
        .load_latest_config(/*fallback_cwd*/ None)
        .await
    {
        Ok(config) => {
            let discovered_thread_config_loader = configured_thread_config_loader(&config);
            config_manager
                .replace_thread_config_loader(Arc::clone(&discovered_thread_config_loader));
            let auth_manager =
                AuthManager::shared_from_config(&config, /*enable_codex_api_key_env*/ false).await;
            config_manager.replace_cloud_requirements_loader(
                Arc::clone(&auth_manager),
                config.chatgpt_base_url,
            );
            shared_auth_manager = Some(auth_manager);
        }
        Err(err) => {
            warn!(error = %err, "Failed to preload config for cloud requirements");
            // TODO(gt): Make cloud requirements preload failures blocking once we can fail-closed.
        }
    };
    let mut config_warnings = Vec::new();
    let (mut config, should_run_personality_migration) = match config_manager
        .load_latest_config(/*fallback_cwd*/ None)
        .await
    {
        Ok(config) => (config, true),
        Err(err) => {
            if strict_config {
                return Err(err);
            }

            let message = config_warning_from_error("Invalid configuration; using defaults.", &err);
            config_warnings.push(message);
            (
                config_manager.load_default_config().await.map_err(|e| {
                    std::io::Error::new(
                        ErrorKind::InvalidData,
                        format!("error loading default config after config error: {e}"),
                    )
                })?,
                false,
            )
        }
    };

    let otel = otel_init::build_provider(
        otel_init::OtelProviderConfig {
            codex_home: config.codex_home.as_path(),
            otel: &config.otel,
            analytics_enabled: config.analytics_enabled,
            runtime_metrics_enabled: config
                .features
                .enabled(features::Feature::RuntimeMetrics),
        },
        env!("CARGO_PKG_VERSION"),
        Some(OTEL_SERVICE_NAME),
        default_analytics_enabled,
    )
    .map_err(|e| {
        std::io::Error::new(
            ErrorKind::InvalidData,
            format!("error loading otel config: {e}"),
        )
    })?;
    otel_init::record_process_start(otel.as_ref(), OTEL_SERVICE_NAME);
    otel_init::install_sqlite_telemetry(otel.as_ref(), OTEL_SERVICE_NAME);
    let state_db = match rollout_state_db::try_init(&config).await {
        Ok(state_db) => Some(state_db),
        Err(err) => {
            let state_db_path = state::state_db_path(config.sqlite_home.as_path());
            return Err(std::io::Error::other(format!(
                "failed to initialize sqlite state db at {}: {err}",
                state_db_path.display()
            )));
        }
    };

    if should_run_personality_migration {
        let effective_toml = config.config_layer_stack.effective_config();
        match effective_toml.try_into() {
            Ok(config_toml) => {
                let personality_migration_thread_store =
                    thread_store_factory::thread_store_from_config(&config, state_db.clone());
                match thread_service::personality_migration::maybe_migrate_personality(
                    &config.codex_home,
                    &config_toml,
                    personality_migration_thread_store.as_ref(),
                )
                .await
                {
                    Ok(thread_service::personality_migration::PersonalityMigrationStatus::Applied) => {
                        config = config_manager
                            .load_latest_config(/*fallback_cwd*/ None)
                            .await
                            .map_err(|err| {
                                std::io::Error::new(
                                    ErrorKind::InvalidData,
                                    format!(
                                        "error reloading config after personality migration: {err}"
                                    ),
                                )
                            })?;
                    }
                    Ok(
                        thread_service::personality_migration::PersonalityMigrationStatus::SkippedMarker
                        | thread_service::personality_migration::PersonalityMigrationStatus::SkippedExplicitPersonality
                        | thread_service::personality_migration::PersonalityMigrationStatus::SkippedNoSessions,
                    ) => {}
                    Err(err) => {
                        warn!(error = %err, "Failed to run personality migration");
                    }
                }
            }
            Err(err) => {
                warn!(error = %err, "Failed to deserialize config for personality migration");
            }
        }
    }

    if let Ok(Some(err)) = check_execpolicy_for_warnings(&config.config_layer_stack).await {
        let (path, range) = exec_policy_warning_location(&err);
        let message = ConfigWarningNotification {
            summary: "Error parsing rules; custom rules not applied.".to_string(),
            details: Some(err.to_string()),
            path,
            range,
        };
        config_warnings.push(message);
    }

    if let Some(warning) = project_config_warning(&config) {
        config_warnings.push(warning);
    }
    for warning in &config.startup_warnings {
        config_warnings.push(ConfigWarningNotification {
            summary: warning.clone(),
            details: None,
            path: None,
            range: None,
        });
    }
    if let Some(warning) =
        sandboxing::system_bwrap_warning(config.permissions.permission_profile())
    {
        config_warnings.push(ConfigWarningNotification {
            summary: warning,
            details: None,
            path: None,
            range: None,
        });
    }

    let feedback = Feedback::new();

    // Install a simple subscriber so `tracing` output is visible. Users can
    // control the log level with `RUST_LOG` and switch to JSON logs with
    // `LOG_FORMAT=json`.
    let stderr_fmt: StderrLogLayer = match log_format_from_env() {
        LogFormat::Json => tracing_subscriber::fmt::layer()
            .json()
            .with_writer(std::io::stderr)
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::FULL)
            .with_filter(EnvFilter::from_default_env())
            .boxed(),
        LogFormat::Default => tracing_subscriber::fmt::layer()
            .with_writer(std::io::stderr)
            .with_span_events(tracing_subscriber::fmt::format::FmtSpan::FULL)
            .with_filter(EnvFilter::from_default_env())
            .boxed(),
    };

    let feedback_layer = feedback.logger_layer();
    let feedback_metadata_layer = feedback.metadata_layer();
    let provider_phase_trace_enabled =
        model_service::initialize_provider_phase_trace(&config.codex_home);
    // Cheap clock-lap timings are a separate opt-in so latency attribution can
    // stay on while the expensive provider-phase diagnostics stay off.
    model_service::initialize_performance_timings(&config.codex_home);
    // `skill-service` cannot depend on `model-service` (cycle), so it reads the
    // cheap-timings gate through this injected hook; it only feeds clock laps.
    skill_service_api::install_phase_trace_hook(model_service::performance_timings_enabled);
    // `thread-store` reads the same cheap-timings gate so the loaded-resume
    // projected read can report phase buckets without pulling in the provider
    // stack; it only feeds clock laps.
    thread_store::install_phase_trace_hook(model_service::performance_timings_enabled);
    let log_db = state_db.clone().map(log_db::start);
    // The persisted log keeps WARN by default so routine chatter stays out of
    // the database. Performance diagnostics are the exception: `thread/read`
    // and turn ack timings are emitted at INFO under a single dedicated target,
    // so admit exactly that target at INFO and nothing else.
    let log_db_layer = log_db
        .clone()
        .map(|layer| layer.with_filter(log_db_targets()));
    let otel_logger_layer = otel.as_ref().and_then(|o| o.logger_layer());
    let otel_tracing_layer = otel.as_ref().and_then(|o| o.tracing_layer());
    let _ = tracing_subscriber::registry()
        .with(stderr_fmt)
        .with(feedback_layer)
        .with(feedback_metadata_layer)
        .with(log_db_layer)
        .with(otel_logger_layer)
        .with(otel_tracing_layer)
        .try_init();
    for warning in &config_warnings {
        match &warning.details {
            Some(details) => error!("{} {}", warning.summary, details),
            None => error!("{}", warning.summary),
        }
    }
    tracing::info!(
        target: "codex_otel.trace_safe.phase",
        event = "provider_phase_gate",
        enabled = provider_phase_trace_enabled,
    );
    let installation_id = resolve_installation_id(&config.codex_home).await?;
    let transport_shutdown_token = CancellationToken::new();
    let mut transport_accept_handles = Vec::<JoinHandle<()>>::new();

    // Pure stdio single-client mode owns shutdown via stdin EOF: the reader
    // posts `ConnectionClosed`, which the main loop turns into the same
    // `shutdown_runtime()` teardown (active turns aborted as `Interrupted`).
    // Signal-driven shutdown therefore only matters when there is another
    // transport (e.g. `--mobile-listen`) or a socket; in those modes SIGTERM
    // must abort the running turn itself instead of waiting for it to finish.
    let single_client_mode =
        matches!(&transport, AppServerTransport::Stdio) && additional_transports.is_empty();
    let shutdown_when_no_connections = single_client_mode;
    let graceful_signal_restart_enabled = !single_client_mode;
    let mut app_server_client_name_rx = None;

    match &transport {
        AppServerTransport::Stdio => {
            let (stdio_client_name_tx, stdio_client_name_rx) = oneshot::channel::<String>();
            app_server_client_name_rx = Some(stdio_client_name_rx);
            start_stdio_connection(
                transport_event_tx.clone(),
                &mut transport_accept_handles,
                stdio_client_name_tx,
            )
            .await?;
        }
        AppServerTransport::UnixSocket { socket_path } => {
            let accept_handle = start_control_socket_acceptor(
                socket_path.clone(),
                transport_event_tx.clone(),
                transport_shutdown_token.clone(),
            )
            .await?;
            transport_accept_handles.push(accept_handle);
        }
        AppServerTransport::WebSocket { bind_address } => {
            let accept_handle = start_websocket_acceptor(
                *bind_address,
                transport_event_tx.clone(),
                transport_shutdown_token.clone(),
                policy_from_settings(&auth)?,
            )
            .await?;
            transport_accept_handles.push(accept_handle);
        }
        AppServerTransport::Off => {}
    }

    for additional_transport in &additional_transports {
        match additional_transport {
            AppServerTransport::WebSocket { bind_address } => {
                let accept_handle = start_websocket_acceptor(
                    *bind_address,
                    transport_event_tx.clone(),
                    transport_shutdown_token.clone(),
                    policy_from_settings(&auth)?,
                )
                .await?;
                transport_accept_handles.push(accept_handle);
            }
            AppServerTransport::Stdio
            | AppServerTransport::UnixSocket { .. }
            | AppServerTransport::Off => {
                return Err(std::io::Error::new(
                    ErrorKind::InvalidInput,
                    "additional app-server transports only support websocket listeners",
                ));
            }
        }
    }

    // Reuse the process-wide `AuthManager` created above instead of building a
    // second one, so cloud requirements, the main processor, and analytics all
    // share one refresh lock and failure cache. `config` here comes from a
    // second `load_latest_config()`. The two loads swap in a discovered thread
    // config loader and a cloud requirements loader between them, but neither
    // can set the four fields the manager derives from (`codex_home`, CLI auth
    // store mode, forced workspace id, ChatGPT base URL): those come from CLI
    // and user config only (`CloudRequirementsToml` has no such keys). So the
    // reused instance still reflects this config's auth settings, including its
    // `chatgpt_base_url`, which analytics also receives from this `config`.
    // `forced_chatgpt_workspace_id` is the only one with a public getter; warn
    // (not just debug_assert) if it ever diverges so release builds leave a
    // trace instead of silently serving the earlier config's restriction.
    let auth_manager = match shared_auth_manager {
        Some(existing) => {
            if existing.forced_chatgpt_workspace_id() != config.forced_chatgpt_workspace_id {
                warn!(
                    "preloaded and main config disagree on the forced ChatGPT workspace id; \
                     keeping the preloaded AuthManager"
                );
            }
            existing
        }
        None => AuthManager::shared_from_config(&config, /*enable_codex_api_key_env*/ false).await,
    };

    let remote_control_requested = runtime_options.remote_control_enabled;
    let remote_control_enabled = remote_control_requested && state_db.is_some();
    if remote_control_requested && state_db.is_none() {
        error!("remote control disabled because sqlite state db is unavailable");
    }
    if transport_accept_handles.is_empty() && !remote_control_enabled {
        return Err(std::io::Error::new(
            ErrorKind::InvalidInput,
            if remote_control_requested && state_db.is_none() {
                "no transport configured; remote control disabled because sqlite state db is unavailable"
            } else {
                "no transport configured; use --listen or enable remote control"
            },
        ));
    }

    let (remote_control_accept_handle, remote_control_handle) = start_remote_control(
        RemoteControlStartConfig {
            remote_control_url: config.chatgpt_base_url.clone(),
            installation_id: installation_id.clone(),
        },
        state_db.clone(),
        auth_manager.clone(),
        transport_event_tx.clone(),
        transport_shutdown_token.clone(),
        app_server_client_name_rx,
        remote_control_enabled,
    )
    .await?;
    transport_accept_handles.push(remote_control_accept_handle);

    let outbound_handle = tokio::spawn(async move {
        let mut outbound_connections = HashMap::<ConnectionId, OutboundConnectionState>::new();
        loop {
            tokio::select! {
                    biased;
                    event = outbound_control_rx.recv() => {
                        let Some(event) = event else {
                            break;
                        };
                        match event {
                            OutboundControlEvent::Opened {
                                connection_id,
                                writer,
                                disconnect_sender,
                                initialized,
                                experimental_api_enabled,
                                opted_out_notification_methods,
                            } => {
                                outbound_connections.insert(
                                    connection_id,
                                    OutboundConnectionState::new(
                                        writer,
                                        initialized,
                                        experimental_api_enabled,
                                        opted_out_notification_methods,
                                        disconnect_sender,
                                    ),
                                );
                            }
                            OutboundControlEvent::Closed { connection_id } => {
                                outbound_connections.remove(&connection_id);
                            }
                            OutboundControlEvent::DisconnectAll => {
                                info!(
                                    "disconnecting {} outbound websocket connection(s) for graceful restart",
                                    outbound_connections.len()
                                );
                                for connection_state in outbound_connections.values() {
                                    connection_state.request_disconnect();
                                }
                                outbound_connections.clear();
                            }
                        }
                    }
                    envelope = outgoing_rx.recv() => {
                    let Some(envelope) = envelope else {
                        break;
                    };
                    route_outgoing_envelope(&mut outbound_connections, envelope).await;
                }
            }
        }
        info!("outbound router task exited (channel closed)");
    });

    let processor_handle = tokio::spawn({
        // Reuse the process-wide instance so analytics shares the same refresh
        // lock and permanent-failure cache as cloud requirements and the main
        // processor.
        let auth_manager = Arc::clone(&auth_manager);
        let analytics_events_client =
            analytics_events_client_from_config(Arc::clone(&auth_manager), &config);
        let outgoing_message_sender = Arc::new(OutgoingMessageSender::new(
            outgoing_tx,
            analytics_events_client.clone(),
        ));
        let initialize_notification_sender = outgoing_message_sender.clone();
        let outbound_control_tx = outbound_control_tx;
        let processor = Arc::new(MessageProcessor::new(MessageProcessorArgs {
            outgoing: outgoing_message_sender,
            analytics_events_client,
            arg0_paths,
            config: Arc::new(config),
            config_manager,
            environment_manager,
            feedback: feedback.clone(),
            log_db,
            state_db: state_db.clone(),
            config_warnings,
            session_source,
            auth_manager,
            installation_id,
            rpc_transport: analytics_rpc_transport(&transport),
            remote_control_handle: Some(remote_control_handle.clone()),
            plugin_startup_tasks: runtime_options.plugin_startup_tasks,
        }));
        let mut thread_created_rx = processor.thread_created_receiver();
        let running_turn_count_rx = processor.subscribe_running_assistant_turn_count();
        let mut connections = HashMap::<ConnectionId, ConnectionState>::new();
        let mut remote_control_status_rx = remote_control_handle.status_receiver();
        let mut remote_control_status = remote_control_status_rx.borrow().clone();
        let transport_shutdown_token = transport_shutdown_token.clone();
        async move {
            let mut listen_for_threads = true;
            let mut shutdown_state = ShutdownState::default();
            loop {
                tokio::select! {
                    shutdown_signal_result = shutdown_signal(), if graceful_signal_restart_enabled && !shutdown_state.forced() => {
                        let signal = match shutdown_signal_result {
                            Ok(signal) => signal,
                            Err(err) => {
                                warn!("failed to listen for shutdown signal: {err}");
                                continue;
                            }
                        };
                        let running_turn_count = *running_turn_count_rx.borrow();
                        if matches!(
                            shutdown_state.on_signal(signal, connections.len(), running_turn_count),
                            ShutdownAction::Finish
                        ) {
                            transport_shutdown_token.cancel();
                            let _ = outbound_control_tx
                                .send(OutboundControlEvent::DisconnectAll)
                                .await;
                            break;
                        }
                    }
                    event = transport_event_rx.recv() => {
                        let Some(event) = event else {
                            break;
                        };
                        match event {
                            TransportEvent::ConnectionOpened {
                                connection_id,
                                origin,
                                writer,
                                disconnect_sender,
                            } => {
                                let outbound_initialized = Arc::new(AtomicBool::new(false));
                                let outbound_experimental_api_enabled =
                                    Arc::new(AtomicBool::new(false));
                                let outbound_opted_out_notification_methods =
                                    Arc::new(RwLock::new(HashSet::new()));
                                if outbound_control_tx
                                    .send(OutboundControlEvent::Opened {
                                        connection_id,
                                        writer,
                                        disconnect_sender,
                                        initialized: Arc::clone(&outbound_initialized),
                                        experimental_api_enabled: Arc::clone(
                                            &outbound_experimental_api_enabled,
                                        ),
                                        opted_out_notification_methods: Arc::clone(
                                            &outbound_opted_out_notification_methods,
                                        ),
                                    })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                connections.insert(
                                    connection_id,
                                    ConnectionState::new(
                                        origin,
                                        outbound_initialized,
                                        outbound_experimental_api_enabled,
                                        outbound_opted_out_notification_methods,
                                    ),
                                );
                            }
                            TransportEvent::ConnectionClosed { connection_id } => {
                                let Some(connection_state) = connections.remove(&connection_id) else {
                                    continue;
                                };
                                if outbound_control_tx
                                    .send(OutboundControlEvent::Closed { connection_id })
                                    .await
                                    .is_err()
                                {
                                    break;
                                }
                                processor.connection_closed(connection_id, &connection_state.session).await;
                                if shutdown_when_no_connections && connections.is_empty() {
                                    break;
                                }
                            }
                            TransportEvent::IncomingMessage { connection_id, message } => {
                                match message {
                                    JSONRPCMessage::Request(request) => {
                                        let Some(connection_state) = connections.get_mut(&connection_id) else {
                                            warn!("dropping request from unknown connection: {connection_id:?}");
                                            continue;
                                        };
                                        let was_initialized =
                                            connection_state.session.initialized();
                                        processor
                                            .process_request(
                                                connection_id,
                                                request,
                                                &transport,
                                                Arc::clone(&connection_state.session),
                                            )
                                            .await;
                                        let opted_out_notification_methods_snapshot = connection_state
                                            .session
                                            .opted_out_notification_methods();
                                        let experimental_api_enabled =
                                            connection_state.session.experimental_api_enabled();
                                        let is_initialized = connection_state.session.initialized();
                                        if let Ok(mut opted_out_notification_methods) = connection_state
                                            .outbound_opted_out_notification_methods
                                            .write()
                                        {
                                            *opted_out_notification_methods =
                                                opted_out_notification_methods_snapshot;
                                        } else {
                                            warn!(
                                                "failed to update outbound opted-out notifications"
                                            );
                                        }
                                        connection_state
                                            .outbound_experimental_api_enabled
                                            .store(
                                                experimental_api_enabled,
                                                std::sync::atomic::Ordering::Release,
                                            );
                                        if !was_initialized && is_initialized {
                                            processor
                                                .send_initialize_notifications_to_connection(
                                                    connection_id,
                                                )
                                                .await;
                                            initialize_notification_sender
                                                .send_server_notification_to_connections(
                                                    &[connection_id],
                                                    ServerNotification::RemoteControlStatusChanged(
                                                        remote_control_status.clone(),
                                                    ),
                                                )
                                                .await;
                                            processor
                                                .connection_initialized(
                                                    connection_id,
                                                    connection_state
                                                        .session
                                                        .request_attestation(),
                                                    crate::message_processor::
                                                        is_host_lifecycle_connection(
                                                            &transport,
                                                            connection_state
                                                                .session
                                                                .app_server_client_name(),
                                                        ),
                                                )
                                                .await;
                                            connection_state
                                                .outbound_initialized
                                                .store(true, std::sync::atomic::Ordering::Release);
                                        }
                                    }
                                    JSONRPCMessage::Response(response) => {
                                        if !connections.contains_key(&connection_id) {
                                            warn!("dropping response from unknown connection: {connection_id:?}");
                                            continue;
                                        }
                                        processor.process_response(response).await;
                                    }
                                    JSONRPCMessage::Notification(notification) => {
                                        if !connections.contains_key(&connection_id) {
                                            warn!("dropping notification from unknown connection: {connection_id:?}");
                                            continue;
                                        }
                                        processor.process_notification(notification).await;
                                    }
                                    JSONRPCMessage::Error(err) => {
                                        if !connections.contains_key(&connection_id) {
                                            warn!("dropping error from unknown connection: {connection_id:?}");
                                            continue;
                                        }
                                        processor.process_error(err).await;
                                    }
                                }
                            }
                        }
                    }
                    changed = remote_control_status_rx.changed() => {
                        if changed.is_err() {
                            continue;
                        }
                        let status = remote_control_status_rx.borrow().clone();
                        if remote_control_status == status {
                            continue;
                        }
                        remote_control_status = status.clone();
                        initialize_notification_sender
                            .send_server_notification(ServerNotification::RemoteControlStatusChanged(
                                RemoteControlStatusChangedNotification {
                                    status: status.status,
                                    installation_id: status.installation_id,
                                    environment_id: status.environment_id,
                                },
                            ))
                            .await;
                    }
                    created = thread_created_rx.recv(), if listen_for_threads => {
                        match created {
                            Ok(thread_created) => {
                                let mut initialized_connection_ids = Vec::new();
                                for (connection_id, connection_state) in &connections {
                                    if connection_state.session.initialized() {
                                        initialized_connection_ids.push(*connection_id);
                                    }
                                }
                                match thread_created {
                                    ThreadCreatedEvent::Started(thread_id) => {
                                        processor
                                            .try_attach_thread_listener(
                                                thread_id,
                                                initialized_connection_ids.clone(),
                                            )
                                            .await;
                                        processor
                                            .emit_thread_started_notification_to_connections(
                                                thread_id,
                                                &initialized_connection_ids,
                                            )
                                            .await;
                                    }
                                    ThreadCreatedEvent::Resumed(thread_id) => {
                                        processor
                                            .try_attach_thread_listener(
                                                thread_id,
                                                initialized_connection_ids.clone(),
                                            )
                                            .await;
                                    }
                                    ThreadCreatedEvent::StatusChanged {
                                        thread_id,
                                        agent_status,
                                    } => {
                                        processor
                                            .emit_thread_status_changed_notification_to_connections(
                                                thread_id,
                                                agent_status,
                                                &initialized_connection_ids,
                                            )
                                            .await;
                                    }
                                    ThreadCreatedEvent::LiveEvent {
                                        thread_id,
                                        turn_id,
                                        event,
                                    } => {
                                        processor
                                            .emit_thread_live_event_notification_to_connections(
                                                thread_id,
                                                turn_id,
                                                event,
                                                &initialized_connection_ids,
                                            )
                                            .await;
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                                // TODO(jif) handle lag.
                                // Assumes thread creation volume is low enough that lag never happens.
                                // If it does, we log and continue without resyncing to avoid attaching
                                // listeners for threads that should remain unsubscribed.
                                warn!("thread_created receiver lagged; skipping resync");
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                listen_for_threads = false;
                            }
                        }
                    }
                }
            }

            if !shutdown_state.forced() {
                // Mirror `client/lifecycle/shutdown`: abort active turns as
                // `Interrupted` and tear down. A second forceable signal during
                // this graceful teardown escalates to a hard exit instead of
                // waiting for it to complete.
                let graceful = async {
                    futures::future::join_all(
                        connections
                            .values()
                            .map(|connection_state| connection_state.session.rpc_gate.shutdown()),
                    )
                    .await;
                    if let Err(error) = processor.shutdown_runtime().await {
                        warn!("runtime shutdown task failed: {error}");
                    }
                };
                tokio::pin!(graceful);
                loop {
                    tokio::select! {
                        () = &mut graceful => break,
                        signal_result = shutdown_signal(), if graceful_signal_restart_enabled && !shutdown_state.forced() => {
                            let signal = match signal_result {
                                Ok(signal) => signal,
                                Err(err) => {
                                    warn!("failed to listen for shutdown signal: {err}");
                                    continue;
                                }
                            };
                            let running_turn_count = *running_turn_count_rx.borrow();
                            if matches!(
                                shutdown_state.on_signal(signal, connections.len(), running_turn_count),
                                ShutdownAction::Finish
                            ) && shutdown_state.forced()
                            {
                                break;
                            }
                        }
                    }
                }
            }
            info!("processor task exited (channel closed)");
        }
    });

    drop(transport_event_tx);

    let _ = processor_handle.await;
    let _ = outbound_handle.await;

    transport_shutdown_token.cancel();
    for handle in transport_accept_handles {
        let _ = handle.await;
    }

    if let Some(otel) = otel {
        otel.shutdown();
    }

    Ok(())
}

fn analytics_rpc_transport(transport: &AppServerTransport) -> AppServerRpcTransport {
    match transport {
        AppServerTransport::Stdio => AppServerRpcTransport::Stdio,
        AppServerTransport::UnixSocket { .. }
        | AppServerTransport::WebSocket { .. }
        | AppServerTransport::Off => AppServerRpcTransport::Websocket,
    }
}

#[cfg(test)]
mod tests {
    use super::LogFormat;
    use super::ShutdownAction;
    use super::ShutdownSignal;
    use super::ShutdownState;
    use pretty_assertions::assert_eq;

    #[test]
    fn first_forceable_signal_requests_graceful_shutdown_even_with_running_turns() {
        let mut state = ShutdownState::default();
        // A running turn must NOT delay the shutdown: we abort it as
        // `Interrupted` and exit immediately, mirroring the RPC path.
        assert!(matches!(
            state.on_signal(ShutdownSignal::Forceable, /*connections*/ 1, /*running*/ 1),
            ShutdownAction::Finish
        ));
        assert!(!state.forced());
    }

    #[test]
    fn second_forceable_signal_escalates_to_forced_exit() {
        let mut state = ShutdownState::default();
        let _ = state.on_signal(ShutdownSignal::Forceable, 1, 1);
        assert!(matches!(
            state.on_signal(ShutdownSignal::Forceable, 1, 1),
            ShutdownAction::Finish
        ));
        assert!(state.forced());
    }

    #[cfg(unix)]
    #[test]
    fn graceful_only_signal_never_escalates_to_forced_exit() {
        let mut state = ShutdownState::default();
        assert!(matches!(
            state.on_signal(ShutdownSignal::GracefulOnly, 1, 1),
            ShutdownAction::Finish
        ));
        // A repeat SIGHUP is a no-op rather than a forced exit.
        assert!(matches!(
            state.on_signal(ShutdownSignal::GracefulOnly, 1, 1),
            ShutdownAction::Noop
        ));
        assert!(!state.forced());
    }

    #[test]
    fn log_format_from_env_value_matches_json_values_case_insensitively() {
        assert_eq!(LogFormat::from_env_value(Some("json")), LogFormat::Json);
        assert_eq!(LogFormat::from_env_value(Some("JSON")), LogFormat::Json);
        assert_eq!(LogFormat::from_env_value(Some("  Json  ")), LogFormat::Json);
    }

    #[test]
    fn log_format_from_env_value_defaults_for_non_json_values() {
        assert_eq!(
            LogFormat::from_env_value(/*value*/ None),
            LogFormat::Default
        );
        assert_eq!(LogFormat::from_env_value(Some("")), LogFormat::Default);
        assert_eq!(LogFormat::from_env_value(Some("text")), LogFormat::Default);
        assert_eq!(LogFormat::from_env_value(Some("jsonl")), LogFormat::Default);
    }

    #[test]
    fn log_db_admits_performance_info_and_keeps_other_targets_at_warn() {
        use std::sync::Mutex;
        use tracing_subscriber::Layer;
        use tracing_subscriber::layer::SubscriberExt;

        #[derive(Clone, Default)]
        struct Capture(std::sync::Arc<Mutex<Vec<(&'static str, tracing::Level)>>>);
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Capture {
            fn on_event(
                &self,
                event: &tracing::Event<'_>,
                _ctx: tracing_subscriber::layer::Context<'_, S>,
            ) {
                self.0
                    .lock()
                    .unwrap()
                    .push((event.metadata().target(), *event.metadata().level()));
            }
        }

        let capture = Capture::default();
        let subscriber = tracing_subscriber::registry()
            .with(capture.clone().with_filter(super::log_db_targets()));
        tracing::subscriber::with_default(subscriber, || {
            tracing::info!(target: "app_server.performance", event = "kept", "info");
            tracing::debug!(target: "app_server.performance", event = "dropped", "debug");
            tracing::info!(
                target: "codex_otel.trace_safe.phase",
                event = "kept",
                "phase info"
            );
            tracing::debug!(
                target: "codex_otel.trace_safe.phase",
                event = "dropped",
                "phase debug"
            );
            tracing::info!(
                target: "codex_otel.trace_safe.payload_capacity",
                event = "kept",
                "payload capacity info"
            );
            tracing::info!(
                target: "app_server.restart_recovery",
                event = "kept",
                "self marker info"
            );
            tracing::info!(target: "codex_core", event = "dropped", "info");
            tracing::warn!(target: "codex_core", event = "kept", "warn");
        });

        let captured = capture.0.lock().unwrap();
        assert_eq!(
            captured.as_slice(),
            &[
                ("app_server.performance", tracing::Level::INFO),
                ("codex_otel.trace_safe.phase", tracing::Level::INFO),
                (
                    "codex_otel.trace_safe.payload_capacity",
                    tracing::Level::INFO
                ),
                ("app_server.restart_recovery", tracing::Level::INFO),
                ("codex_core", tracing::Level::WARN),
            ],
            "only the whitelisted INFO targets and other-target WARN may reach the log DB"
        );
    }

    #[tokio::test]
    async fn performance_info_reaches_the_log_database() {
        use tracing_subscriber::Layer;
        use tracing_subscriber::util::SubscriberInitExt as _;
        use tracing_subscriber::layer::SubscriberExt;

        let codex_home = tempfile::TempDir::new().expect("temp codex home");
        let runtime = state::StateRuntime::init(
            codex_home.path().to_path_buf(),
            "log-db-filter-test".to_string(),
        )
        .await
        .expect("initialize state runtime");
        let layer = state::log_db::start(runtime.clone());
        let subscriber = tracing_subscriber::registry()
            .with(layer.clone().with_filter(super::log_db_targets()));
        let guard = subscriber.set_default();

        tracing::info!(
            target: "app_server.performance",
            event = "turn_start_completed",
            handler_ms = 12.5_f64,
            "persisted performance event"
        );
        tracing::info!(target: "codex_core", event = "noise", "must not persist");
        layer.flush().await;
        drop(guard);

        let rows = runtime
            .query_logs(&state::LogQuery::default())
            .await
            .expect("query logs");
        let persisted: Vec<_> = rows
            .iter()
            .filter(|row| row.target == "app_server.performance")
            .collect();
        assert_eq!(
            persisted.len(),
            1,
            "exactly the performance INFO event should be stored, got {persisted:#?}"
        );
        let body = persisted[0].message.as_deref().expect("log body");
        assert!(body.contains("turn_start_completed"), "body: {body}");
        assert!(body.contains("handler_ms"), "body: {body}");
        assert!(
            rows.iter().all(|row| row.target != "codex_core"),
            "non-performance INFO must stay out of the log DB"
        );
    }

    /// The resume lock-wait event is emitted from thread-service, not
    /// app-server, so assert it persists through the same filter rather than
    /// only testing app-server-local events.
    #[tokio::test]
    async fn resume_apply_waits_info_reaches_the_log_database() {
        use tracing_subscriber::Layer;
        use tracing_subscriber::util::SubscriberInitExt as _;
        use tracing_subscriber::layer::SubscriberExt;

        let codex_home = tempfile::TempDir::new().expect("temp codex home");
        let runtime = state::StateRuntime::init(
            codex_home.path().to_path_buf(),
            "resume-waits-log-db-test".to_string(),
        )
        .await
        .expect("initialize state runtime");
        let layer = state::log_db::start(runtime.clone());
        let subscriber = tracing_subscriber::registry()
            .with(layer.clone().with_filter(super::log_db_targets()));
        let guard = subscriber.set_default();

        tracing::info!(
            target: "app_server.performance",
            parent: None,
            event = "resume_apply_waits",
            thread_id = %"01a1ed40-e734-7b32-93f3-cbabe98cef87",
            settings_lock_ms = 1.5_f64,
            state_lock_ms = 2.5_f64,
            final_state_lock_ms = 3.5_f64,
            mcp_state_lock_ms = 4.5_f64,
            mcp_read_wait_ms = 5.5_f64,
            "resume metadata apply lock waits"
        );
        layer.flush().await;
        drop(guard);

        let rows = runtime
            .query_logs(&state::LogQuery::default())
            .await
            .expect("query logs");
        let persisted: Vec<_> = rows
            .iter()
            .filter(|row| row.target == "app_server.performance")
            .collect();
        assert_eq!(persisted.len(), 1, "resume waits must persist: {rows:#?}");
        let body = persisted[0].message.as_deref().expect("log body");
        for field in [
            "resume_apply_waits",
            "settings_lock_ms",
            "state_lock_ms",
            "final_state_lock_ms",
            "mcp_state_lock_ms",
            "mcp_read_wait_ms",
        ] {
            assert!(body.contains(field), "body missing {field}: {body}");
        }
    }
}
