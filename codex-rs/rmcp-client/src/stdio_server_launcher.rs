//! Launch MCP stdio servers and return the transport rmcp should use.
//!
//! This module owns the "where does the server process run?" decision:
//!
//! - [`LocalStdioServerLauncher`] starts the configured command as a child of
//!   the orchestrator process.
//! - [`ExecutorStdioServerLauncher`] starts the configured command through the
//!   executor process API.
//!
//! Both paths return [`StdioServerTransport`], so `RmcpClient` can hand the
//! resulting byte stream to rmcp without knowing where the process lives. The
//! executor-specific byte adaptation lives in `executor_process_transport`.

use std::collections::HashMap;
use std::ffi::OsString;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;
#[cfg(unix)]
use std::thread::sleep;
#[cfg(unix)]
use std::thread::spawn;
use std::time::Duration;

use anyhow::Result;
use anyhow::anyhow;
use codex_config_types::McpServerEnvVar;
use codex_exec_server_protocol::ExecEnvPolicy;
use codex_exec_server_protocol::ExecParams;
#[cfg(unix)]
use codex_utils_pty::process_group::kill_process_group;
#[cfg(unix)]
use codex_utils_pty::process_group::terminate_process_group;
use exec_server_api::ExecBackend;
use exec_server_api::ExecProcess;
use futures::FutureExt;
use futures::future::BoxFuture;
use mcp_types::CooperativeProcessIdentity;
use mcp_types::ObservedComputerUseCapsuleEntry;
use mcp_types::PACKAGED_COMPUTER_USE_CAPSULE_ENTRY;
use mcp_types::PackagedComputerUse;
use protocol::config_types::ShellEnvironmentPolicyInherit;
use rmcp::service::RoleClient;
use rmcp::service::RxJsonRpcMessage;
use rmcp::service::TxJsonRpcMessage;
use rmcp::transport::Transport;
use rmcp::transport::child_process::TokioChildProcess;
use tokio::io::AsyncBufReadExt;
use tokio::io::BufReader;
use tokio::process::Command;
use tracing::info;
use tracing::warn;

use crate::executor_process_transport::ExecutorProcessTransport;
use crate::program_resolver;
use crate::utils::create_env_for_mcp_server;
use crate::utils::create_env_overlay_for_remote_mcp_server;
use crate::utils::remote_mcp_env_var_names;

// General purpose public code.

/// Launches an MCP stdio server and returns the transport for rmcp.
///
/// This trait is the boundary between MCP lifecycle code and process placement.
/// `RmcpClient` owns MCP operations such as `initialize` and `tools/list`; the
/// launcher owns starting the configured command and producing an rmcp
/// [`Transport`] over the server's stdin/stdout bytes.
pub trait StdioServerLauncher: private::Sealed + Send + Sync {
    /// Start the configured stdio server and return its rmcp-facing transport.
    fn launch(
        &self,
        command: StdioServerCommand,
    ) -> BoxFuture<'static, io::Result<StdioServerTransport>>;
}

/// Command-line process shape shared by stdio server launchers.
#[derive(Clone)]
pub struct StdioServerCommand {
    program: OsString,
    args: Vec<OsString>,
    env: Option<HashMap<OsString, OsString>>,
    env_vars: Vec<McpServerEnvVar>,
    cwd: Option<PathBuf>,
}

/// Client-side rmcp transport for a launched MCP stdio server.
///
/// The concrete process placement stays private to this module. `RmcpClient`
/// only sees the standard rmcp transport abstraction and can pass this value
/// directly to `rmcp::service::serve_client`.
pub struct StdioServerTransport {
    inner: StdioServerTransportInner,
    process: StdioServerProcessHandle,
}

pub(crate) type PackagedComputerUseConnectionState = Arc<Mutex<Option<PackagedComputerUse>>>;

static PACKAGED_CONNECTION_SEQUENCE: AtomicU64 = AtomicU64::new(1);

enum StdioServerTransportInner {
    Local(TokioChildProcess),
    Executor(ExecutorProcessTransport),
}

impl Transport<RoleClient> for StdioServerTransport {
    type Error = io::Error;

    fn send(
        &mut self,
        item: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send + 'static {
        // Both variants already implement rmcp's transport contract. This
        // wrapper keeps process placement private while leaving rmcp's send
        // semantics unchanged.
        let process = self.process.clone();
        let send = match &mut self.inner {
            StdioServerTransportInner::Local(transport) => transport.send(item).boxed(),
            StdioServerTransportInner::Executor(transport) => transport.send(item).boxed(),
        };
        async move {
            let result = send.await;
            if result.is_err() {
                process.invalidate();
            }
            result
        }
        .boxed()
    }

    fn receive(&mut self) -> impl Future<Output = Option<RxJsonRpcMessage<RoleClient>>> + Send {
        // rmcp reads from the same transport shape for both placements. The
        // executor variant turns pushed process-output events back into the
        // line-delimited JSON stream expected by rmcp.
        let process = self.process.clone();
        async move {
            let result = match &mut self.inner {
                StdioServerTransportInner::Local(transport) => transport.receive().await,
                StdioServerTransportInner::Executor(transport) => transport.receive().await,
            };
            if result.is_none() {
                process.invalidate();
            }
            result
        }
    }

    async fn close(&mut self) -> std::result::Result<(), Self::Error> {
        self.process.terminate().await?;
        match &mut self.inner {
            StdioServerTransportInner::Local(transport) => transport.close().await,
            StdioServerTransportInner::Executor(transport) => transport.close().await,
        }
    }
}

impl StdioServerTransport {
    pub(crate) fn process_handle(&self) -> StdioServerProcessHandle {
        self.process.clone()
    }
}

impl StdioServerCommand {
    /// Build the stdio process parameters before choosing where the process
    /// runs.
    pub(super) fn new(
        program: OsString,
        args: Vec<OsString>,
        env: Option<HashMap<OsString, OsString>>,
        env_vars: Vec<McpServerEnvVar>,
        cwd: Option<PathBuf>,
    ) -> Self {
        Self {
            program,
            args,
            env,
            env_vars,
            cwd,
        }
    }
}

// Local public implementation.

/// Starts MCP stdio servers as local child processes.
///
/// This is the existing behavior for local MCP servers: the orchestrator
/// process spawns the configured command and rmcp talks to the child's local
/// stdin/stdout pipes directly.
#[derive(Clone)]
pub struct LocalStdioServerLauncher {
    fallback_cwd: PathBuf,
}

impl LocalStdioServerLauncher {
    /// Creates a local stdio launcher.
    ///
    /// `fallback_cwd` is used when the MCP server config omits `cwd`, so
    /// relative commands resolve from the caller's runtime working directory.
    pub fn new(fallback_cwd: PathBuf) -> Self {
        Self { fallback_cwd }
    }
}

impl StdioServerLauncher for LocalStdioServerLauncher {
    fn launch(
        &self,
        command: StdioServerCommand,
    ) -> BoxFuture<'static, io::Result<StdioServerTransport>> {
        let fallback_cwd = self.fallback_cwd.clone();
        async move { Self::launch_server(command, fallback_cwd) }.boxed()
    }
}

// Local private implementation.

const PROCESS_GROUP_TERM_GRACE_PERIOD: Duration = Duration::from_secs(2);

#[cfg(unix)]
struct LocalProcessTerminator {
    process_group_id: u32,
}

#[cfg(windows)]
struct LocalProcessTerminator {
    pid: u32,
}

#[cfg(not(any(unix, windows)))]
struct LocalProcessTerminator;

#[derive(Clone)]
pub(crate) struct StdioServerProcessHandle {
    inner: Arc<StdioServerProcessHandleInner>,
}

struct StdioServerProcessHandleInner {
    program_name: String,
    kind: StdioServerProcessKind,
    terminated: AtomicBool,
    packaged_connection: Option<PackagedComputerUseConnectionState>,
}

enum StdioServerProcessKind {
    Local(Option<LocalProcessTerminator>),
    Executor(Arc<dyn ExecProcess>),
}

mod private {
    pub trait Sealed {}
}

impl private::Sealed for LocalStdioServerLauncher {}

impl LocalStdioServerLauncher {
    fn launch_server(
        command: StdioServerCommand,
        fallback_cwd: PathBuf,
    ) -> io::Result<StdioServerTransport> {
        let StdioServerCommand {
            program,
            args,
            env,
            env_vars,
            cwd,
        } = command;
        let program_name = program.to_string_lossy().into_owned();
        let envs = create_env_for_mcp_server(env, &env_vars).map_err(io::Error::other)?;
        let cwd = cwd.unwrap_or(fallback_cwd);
        let resolved_program =
            program_resolver::resolve(program, &envs, &cwd).map_err(io::Error::other)?;

        let mut command = Command::new(resolved_program);
        command
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .current_dir(cwd)
            .env_clear()
            .envs(envs)
            .args(args);
        #[cfg(unix)]
        command.process_group(0);

        let (transport, stderr) = TokioChildProcess::builder(command)
            .stderr(Stdio::piped())
            .spawn()?;
        let process = StdioServerProcessHandle::local(
            program_name.clone(),
            transport.id().map(LocalProcessTerminator::new),
            None,
        );

        if let Some(stderr) = stderr {
            tokio::spawn(async move {
                let mut reader = BufReader::new(stderr).lines();
                loop {
                    match reader.next_line().await {
                        Ok(Some(line)) => {
                            info!("MCP server stderr ({program_name}): {line}");
                        }
                        Ok(None) => break,
                        Err(error) => {
                            warn!("Failed to read MCP server stderr ({program_name}): {error}");
                            break;
                        }
                    }
                }
            });
        }

        Ok(StdioServerTransport {
            inner: StdioServerTransportInner::Local(transport),
            process,
        })
    }
}

impl LocalProcessTerminator {
    fn new(process_group_id: u32) -> Self {
        #[cfg(unix)]
        {
            Self { process_group_id }
        }
        #[cfg(windows)]
        {
            Self {
                pid: process_group_id,
            }
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = process_group_id;
            Self
        }
    }

    #[cfg(unix)]
    fn terminate(&self) {
        let process_group_id = self.process_group_id;
        let should_escalate = match terminate_process_group(process_group_id) {
            Ok(exists) => exists,
            Err(error) => {
                warn!("Failed to terminate MCP process group {process_group_id}: {error}");
                false
            }
        };
        if should_escalate {
            spawn(move || {
                sleep(PROCESS_GROUP_TERM_GRACE_PERIOD);
                if let Err(error) = kill_process_group(process_group_id) {
                    warn!("Failed to kill MCP process group {process_group_id}: {error}");
                }
            });
        }
    }

    #[cfg(windows)]
    fn terminate(&self) {
        let _ = std::process::Command::new("taskkill")
            .arg("/PID")
            .arg(self.pid.to_string())
            .arg("/T")
            .arg("/F")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }

    #[cfg(not(any(unix, windows)))]
    fn terminate(&self) {}
}

impl StdioServerProcessHandle {
    fn local(
        program_name: String,
        terminator: Option<LocalProcessTerminator>,
        packaged_connection: Option<PackagedComputerUseConnectionState>,
    ) -> Self {
        Self {
            inner: Arc::new(StdioServerProcessHandleInner {
                program_name,
                kind: StdioServerProcessKind::Local(terminator),
                terminated: AtomicBool::new(false),
                packaged_connection,
            }),
        }
    }

    pub(crate) fn executor(program_name: String, process: Arc<dyn ExecProcess>) -> Self {
        Self {
            inner: Arc::new(StdioServerProcessHandleInner {
                program_name,
                kind: StdioServerProcessKind::Executor(process),
                terminated: AtomicBool::new(false),
                packaged_connection: None,
            }),
        }
    }

    pub(crate) async fn terminate(&self) -> io::Result<()> {
        self.invalidate();
        if self.inner.terminated.swap(true, Ordering::AcqRel) {
            return Ok(());
        }

        match &self.inner.kind {
            StdioServerProcessKind::Local(Some(terminator)) => {
                terminator.terminate();
                Ok(())
            }
            StdioServerProcessKind::Local(None) => Ok(()),
            StdioServerProcessKind::Executor(process) => match process.terminate().await {
                Ok(()) => Ok(()),
                Err(error) => {
                    self.inner.terminated.store(false, Ordering::Release);
                    Err(io::Error::other(error))
                }
            },
        }
    }

    pub(crate) fn invalidate(&self) {
        if let Some(connection) = &self.inner.packaged_connection
            && let Ok(mut fact) = connection.lock()
        {
            *fact = None;
        }
    }
}

impl Drop for StdioServerProcessHandleInner {
    fn drop(&mut self) {
        if let Some(connection) = &self.packaged_connection
            && let Ok(mut fact) = connection.lock()
        {
            *fact = None;
        }
        if self.terminated.swap(true, Ordering::AcqRel) {
            return;
        }

        match &self.kind {
            StdioServerProcessKind::Local(Some(terminator)) => {
                terminator.terminate();
            }
            StdioServerProcessKind::Local(None) => {}
            StdioServerProcessKind::Executor(process) => {
                let process = Arc::clone(process);
                let program_name = self.program_name.clone();
                let Ok(handle) = tokio::runtime::Handle::try_current() else {
                    warn!(
                        "Could not schedule remote MCP server process termination on drop ({}): no Tokio runtime is available",
                        self.program_name
                    );
                    return;
                };

                std::mem::drop(handle.spawn(async move {
                    if let Err(error) = process.terminate().await {
                        warn!(
                            "Failed to terminate remote MCP server process on drop ({program_name}): {error}"
                        );
                    }
                }));
            }
        }
    }
}

pub(crate) async fn launch_packaged_computer_use(
    observation: ObservedComputerUseCapsuleEntry,
    connection_state: PackagedComputerUseConnectionState,
) -> io::Result<StdioServerTransport> {
    launch_packaged_computer_use_with_after_spawn(observation, connection_state, |_| {}).await
}

async fn launch_packaged_computer_use_with_after_spawn(
    observation: ObservedComputerUseCapsuleEntry,
    connection_state: PackagedComputerUseConnectionState,
    after_spawn: impl FnOnce(u32),
) -> io::Result<StdioServerTransport> {
    if let Ok(mut fact) = connection_state.lock() {
        *fact = None;
    }
    let identity = runtime_launcher::PayloadCapsuleIdentity {
        state_root: observation.launcher_state_root.clone(),
        capsule_root: observation.capsule_root.clone(),
        release_id: observation.release_id.clone(),
        launch_instance_id: observation.launch_instance_id.clone(),
        spawn_attempt_id: observation.spawn_attempt_id.clone(),
    };
    let target = runtime_launcher::CapsuleTarget {
        os: observation.target_os.clone(),
        arch: observation.target_arch.clone(),
    };
    let guard = runtime_launcher::begin_cooperative_capsule_spawn(
        identity,
        target,
        PACKAGED_COMPUTER_USE_CAPSULE_ENTRY,
    )
    .map_err(io::Error::other)?;
    if guard.verified_entry().path != observation.executable_path
        || guard.verified_entry().sha256 != observation.executable_sha256
    {
        return Err(io::Error::other(
            "Computer Use capsule observation changed before spawn",
        ));
    }

    let mut command = Command::new(&guard.verified_entry().path);
    command
        .kill_on_drop(true)
        .arg("mcp-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .current_dir(&observation.capsule_root)
        .env_clear();
    // These values affect helper presentation/overlay routing only. The host
    // allowlists them from its own process environment after executable
    // identity has been selected exclusively from the verified capsule fact;
    // neither value participates in classification or spawn-path selection.
    for key in [
        "MORPHEUS_COMPUTER_USE_ACTIVATION_SECRET",
        "MORPHEUS_COMPUTER_USE_ACTIVATION_SOCKET_PATH",
        "MORPHEUS_COMPUTER_USE_OVERLAY_SOCKET_PATH",
        "MORPHEUS_COMPUTER_USE_STABLE_HELPER_APP_PATH",
    ] {
        if let Some(value) = std::env::var_os(key) {
            command.env(key, value);
        }
    }
    #[cfg(unix)]
    command.process_group(0);

    let program_name = guard.verified_entry().path.display().to_string();
    let (transport, stderr) = TokioChildProcess::builder(command)
        .stderr(Stdio::piped())
        .spawn()?;
    let Some(pid) = transport.id() else {
        let proof_error = io::Error::other("Computer Use child has no process id");
        let cleanup_result = cleanup_failed_packaged_spawn(transport, None, None, None).await;
        return Err(proof_and_cleanup_error(proof_error, cleanup_result));
    };
    after_spawn(pid);
    let pid_i32 = match i32::try_from(pid) {
        Ok(pid) => pid,
        Err(error) => {
            let proof_error = io::Error::other(error);
            let cleanup_result =
                cleanup_failed_packaged_spawn(transport, Some(pid), None, None).await;
            return Err(proof_and_cleanup_error(proof_error, cleanup_result));
        }
    };
    let process_identity =
        runtime_launcher::ProcessIdentity::observe(pid_i32).and_then(|identity| {
            identity.ok_or_else(|| {
                io::Error::other("Computer Use child exited before identity observation")
            })
        });
    let fingerprint = guard.confirm().map_err(io::Error::other);
    let observed_identity = process_identity.as_ref().ok().copied();
    let (process_identity, fingerprint) = match (process_identity, fingerprint) {
        (Ok(process_identity), Ok(fingerprint)) => (process_identity, fingerprint),
        (identity_result, fingerprint_result) => {
            let proof_error = identity_result
                .err()
                .or_else(|| fingerprint_result.err())
                .unwrap_or_else(|| io::Error::other("Computer Use spawn proof failed"));
            let cleanup_result = cleanup_failed_packaged_spawn(
                transport,
                Some(pid),
                Some(pid_i32),
                observed_identity,
            )
            .await;
            return Err(proof_and_cleanup_error(proof_error, cleanup_result));
        }
    };
    drop(guard);
    let terminator = LocalProcessTerminator::new(pid);
    let process = StdioServerProcessHandle::local(
        program_name.clone(),
        Some(terminator),
        Some(Arc::clone(&connection_state)),
    );
    let sequence = PACKAGED_CONNECTION_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    let fact = PackagedComputerUse {
        connection_id: format!(
            "packaged-computer-use:{}:{}:{sequence}",
            process_identity.pid, process_identity.start_identity
        ),
        process: CooperativeProcessIdentity {
            pid: process_identity.pid,
            start_identity: process_identity.start_identity,
        },
        observation_key: observation.observation_id,
        release_id: observation.release_id,
        launch_instance_id: observation.launch_instance_id,
        spawn_attempt_id: observation.spawn_attempt_id,
        executable_path: fingerprint.canonical_path,
        executable_sha256: fingerprint.sha256,
    };
    connection_state
        .lock()
        .map_err(|_| io::Error::other("Computer Use connection state is poisoned"))?
        .replace(fact);

    if let Some(stderr) = stderr {
        tokio::spawn(async move {
            let mut reader = BufReader::new(stderr).lines();
            while let Ok(Some(line)) = reader.next_line().await {
                info!("MCP server stderr ({program_name}): {line}");
            }
        });
    }

    Ok(StdioServerTransport {
        inner: StdioServerTransportInner::Local(transport),
        process,
    })
}

async fn cleanup_failed_packaged_spawn(
    transport: TokioChildProcess,
    pid: Option<u32>,
    pid_for_observation: Option<i32>,
    observed_identity: Option<runtime_launcher::ProcessIdentity>,
) -> io::Result<()> {
    let mut child = transport
        .into_inner()
        .ok_or_else(|| io::Error::other("Computer Use child handle is unavailable for cleanup"))?;
    let mut cleanup_errors = Vec::new();

    #[cfg(unix)]
    if let Err(error) = pid.map(terminate_process_group).transpose().map(|_| ()) {
        cleanup_errors.push(format!("send process-group TERM: {error}"));
    }

    // Own and wait the exact child handle while CooperativeCapsuleSpawnGuard
    // still holds the state lock. Even if the direct child exits during the
    // TERM grace period, a same-PGID descendant may ignore TERM, so group KILL
    // is unconditional rather than merely the timeout branch.
    let direct_wait = tokio::select! {
        result = child.wait() => Some(result.map(|_| ())),
        _ = tokio::time::sleep(PROCESS_GROUP_TERM_GRACE_PERIOD) => None,
    };

    #[cfg(unix)]
    if let Err(error) = pid.map(kill_process_group).transpose().map(|_| ()) {
        cleanup_errors.push(format!("send process-group KILL: {error}"));
    }

    match direct_wait {
        Some(Ok(())) => {}
        Some(Err(error)) => {
            cleanup_errors.push(format!("wait for exact child: {error}"));
            if let Err(error) = Box::into_pin(child.kill()).await {
                cleanup_errors.push(format!("kill and reap exact child: {error}"));
            }
        }
        None => {
            if let Err(error) = Box::into_pin(child.kill()).await {
                cleanup_errors.push(format!("kill and reap exact child: {error}"));
            }
        }
    }

    #[cfg(unix)]
    if let Some(pgid) = pid_for_observation
        && let Err(error) = wait_for_process_group_empty(pgid).await
    {
        cleanup_errors.push(format!("verify process group empty: {error}"));
    }

    if let Some(identity) = observed_identity {
        match identity.is_alive() {
            Ok(false) => {}
            Ok(true) => cleanup_errors.push(format!(
                "Computer Use child identity {}/{} is still alive",
                identity.pid, identity.start_identity
            )),
            Err(error) => cleanup_errors.push(format!(
                "observe Computer Use child identity {}/{}: {error}",
                identity.pid, identity.start_identity
            )),
        }
    } else if let Some(pid) = pid_for_observation {
        match runtime_launcher::ProcessIdentity::observe(pid) {
            Ok(None) => {}
            Ok(Some(identity)) => cleanup_errors.push(format!(
                "Computer Use child pid {pid} still resolves as start identity {}",
                identity.start_identity
            )),
            Err(error) => {
                cleanup_errors.push(format!("observe Computer Use child pid {pid}: {error}"))
            }
        }
    }

    if cleanup_errors.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(cleanup_errors.join("; ")))
    }
}

#[cfg(unix)]
async fn wait_for_process_group_empty(pgid: i32) -> io::Result<()> {
    let deadline = tokio::time::Instant::now() + PROCESS_GROUP_TERM_GRACE_PERIOD;
    loop {
        if !runtime_launcher::process_group_exists(pgid)? {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(io::Error::other(format!(
                "process group {pgid} still exists after KILL"
            )));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

fn proof_and_cleanup_error(proof_error: io::Error, cleanup_result: io::Result<()>) -> io::Error {
    match cleanup_result {
        Ok(()) => proof_error,
        Err(cleanup_error) => io::Error::other(format!(
            "Computer Use spawn proof failed: {proof_error}; failed to prove child cleanup before releasing capsule lock: {cleanup_error}"
        )),
    }
}

// Remote public implementation.

/// Starts MCP stdio servers through the executor process API.
///
/// MCP framing still runs in the orchestrator. The executor only owns the
/// child process and transports raw stdin/stdout/stderr bytes, so it does not
/// need to know about MCP methods such as `initialize` or `tools/list`.
#[derive(Clone)]
pub struct ExecutorStdioServerLauncher {
    exec_backend: Arc<dyn ExecBackend>,
    fallback_cwd: PathBuf,
}

impl ExecutorStdioServerLauncher {
    /// Creates a stdio server launcher backed by the executor process API.
    ///
    /// `fallback_cwd` is used only when the MCP server config omits `cwd`.
    /// Executor `process/start` requires an explicit working directory, unlike
    /// local `tokio::process::Command`, which can inherit the orchestrator cwd.
    pub fn new(exec_backend: Arc<dyn ExecBackend>, fallback_cwd: PathBuf) -> Self {
        Self {
            exec_backend,
            fallback_cwd,
        }
    }
}

impl StdioServerLauncher for ExecutorStdioServerLauncher {
    fn launch(
        &self,
        command: StdioServerCommand,
    ) -> BoxFuture<'static, io::Result<StdioServerTransport>> {
        let exec_backend = Arc::clone(&self.exec_backend);
        let fallback_cwd = self.fallback_cwd.clone();
        async move { Self::launch_server(command, exec_backend, fallback_cwd).await }.boxed()
    }
}

#[cfg(all(test, unix))]
mod packaged_tests {
    use super::*;
    use sha2::Digest;
    use std::os::unix::fs::PermissionsExt;

    fn packaged_observation(
        temp: &tempfile::TempDir,
        helper: &[u8],
    ) -> (ObservedComputerUseCapsuleEntry, PathBuf) {
        let state_root = temp.path().join("state");
        let capsule_root = temp.path().join("capsule");
        let executable = capsule_root.join(PACKAGED_COMPUTER_USE_CAPSULE_ENTRY);
        std::fs::create_dir_all(executable.parent().expect("helper parent")).expect("helper dirs");
        std::fs::write(&executable, helper).expect("helper");
        let directories = [
            "payload",
            "payload/Root Worker Runtime.app",
            "payload/Root Worker Runtime.app/Contents",
            "payload/Root Worker Runtime.app/Contents/Resources",
            "payload/Root Worker Runtime.app/Contents/Resources/computer-use-helper",
            "payload/Root Worker Runtime.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app",
            "payload/Root Worker Runtime.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app/Contents",
            "payload/Root Worker Runtime.app/Contents/Resources/computer-use-helper/Root Worker Computer Use.app/Contents/MacOS",
        ];
        for directory in std::iter::once(capsule_root.clone()).chain(
            directories
                .iter()
                .map(|directory| capsule_root.join(directory)),
        ) {
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(0o755))
                .expect("directory mode");
        }
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
            .expect("helper mode");
        let digest = format!("{:x}", sha2::Sha256::digest(helper));
        let mut entries = directories
            .iter()
            .map(|path| serde_json::json!({"type": "directory", "path": path}))
            .collect::<Vec<_>>();
        entries.push(serde_json::json!({
            "type": "file",
            "path": PACKAGED_COMPUTER_USE_CAPSULE_ENTRY,
            "sha256": digest,
            "executable": true
        }));
        let mut manifest: runtime_launcher::CapsuleManifest =
            serde_json::from_value(serde_json::json!({
                "schemaVersion": 2,
                "releaseId": format!("sha256:{}", "0".repeat(64)),
                "target": {"os": "darwin", "arch": "arm64"},
                "launch": {
                    "executable": PACKAGED_COMPUTER_USE_CAPSULE_ENTRY,
                    "arguments": []
                },
                "processSupervision": {
                    "contract": "cooperative-observed-v1",
                    "prohibitedBehaviors": [
                        "daemonize",
                        "double-fork",
                        "setsid",
                        "process-group-escape"
                    ]
                },
                "entries": entries,
                "metadata": null
            }))
            .expect("manifest");
        manifest.release_id = runtime_launcher::compute_release_id(&manifest).expect("release id");
        std::fs::write(
            capsule_root.join("capsule.json"),
            serde_json::to_vec_pretty(&manifest).expect("manifest json"),
        )
        .expect("write manifest");
        std::fs::set_permissions(
            capsule_root.join("capsule.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .expect("manifest mode");

        let capsule = runtime_launcher::CapsuleRef {
            release_id: manifest.release_id.clone(),
            root: capsule_root.clone(),
            entrypoint: executable.clone(),
            metadata: serde_json::Value::Null,
        };
        let mut control = serde_json::to_value(runtime_launcher::ControlState::initialize(
            runtime_launcher::TrustedSeed {
                capsule,
                trust_anchor: temp.path().join("outer.app"),
                metadata: serde_json::Value::Null,
            },
        ))
        .expect("control");
        control["activeLaunch"] = serde_json::json!({
            "selected": control["selected"].clone(),
            "launchInstanceId": "launch-1",
            "spawnAttemptId": "spawn-1",
            "phase": "spawn_planned",
            "knownDescendants": []
        });
        let paths = runtime_launcher::LauncherPaths::new(state_root.clone());
        std::fs::create_dir_all(paths.control.control.parent().expect("control file parent"))
            .expect("state paths");
        std::fs::write(
            &paths.control.control,
            serde_json::to_vec_pretty(&control).expect("control json"),
        )
        .expect("control file");

        (
            ObservedComputerUseCapsuleEntry {
                observation_id: "observation-1".to_string(),
                launcher_state_root: state_root,
                release_id: manifest.release_id,
                launch_instance_id: "launch-1".to_string(),
                spawn_attempt_id: "spawn-1".to_string(),
                capsule_root,
                target_os: "darwin".to_string(),
                target_arch: "arm64".to_string(),
                executable_path: std::fs::canonicalize(&executable).expect("canonical helper path"),
                executable_sha256: digest,
            },
            executable,
        )
    }

    #[tokio::test]
    async fn verified_direct_spawn_fact_is_scoped_to_live_transport() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (observation, _) = packaged_observation(&temp, b"#!/bin/sh\nsleep 30\n");
        let state = Arc::new(Mutex::new(None));
        let mut transport = launch_packaged_computer_use(observation, Arc::clone(&state))
            .await
            .expect("launch packaged helper");
        let fact = state.lock().expect("state").clone().expect("live fact");
        assert!(
            runtime_launcher::ProcessIdentity {
                pid: fact.process.pid,
                start_identity: fact.process.start_identity,
            }
            .is_alive()
            .expect("process identity")
        );

        transport.close().await.expect("close transport");
        assert!(state.lock().expect("state").is_none());
    }

    #[tokio::test]
    async fn immediate_exit_never_leaves_a_connection_fact() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (observation, _) = packaged_observation(&temp, b"#!/bin/sh\nexit 0\n");
        let state = Arc::new(Mutex::new(None));
        match launch_packaged_computer_use(observation, Arc::clone(&state)).await {
            Ok(mut transport) => {
                assert!(transport.receive().await.is_none());
            }
            Err(_) => {}
        }
        assert!(state.lock().expect("state").is_none());
    }

    #[tokio::test]
    async fn parallel_connections_receive_distinct_facts_without_cross_invalidation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (observation, _) = packaged_observation(&temp, b"#!/bin/sh\nsleep 30\n");
        let first_state = Arc::new(Mutex::new(None));
        let second_state = Arc::new(Mutex::new(None));
        let mut first = launch_packaged_computer_use(observation.clone(), Arc::clone(&first_state))
            .await
            .expect("first launch");
        let mut second = launch_packaged_computer_use(observation, Arc::clone(&second_state))
            .await
            .expect("second launch");
        let first_id = first_state
            .lock()
            .expect("first state")
            .as_ref()
            .expect("first fact")
            .connection_id
            .clone();
        let second_id = second_state
            .lock()
            .expect("second state")
            .as_ref()
            .expect("second fact")
            .connection_id
            .clone();
        assert_ne!(first_id, second_id);

        first.close().await.expect("close first");
        assert!(first_state.lock().expect("first state").is_none());
        assert!(second_state.lock().expect("second state").is_some());
        second.close().await.expect("close second");
    }

    #[tokio::test]
    async fn fingerprint_drift_terminates_child_without_connection_fact() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (observation, executable) = packaged_observation(&temp, b"#!/bin/sh\nsleep 30\n");
        let state = Arc::new(Mutex::new(None));
        let observed_pid = Arc::new(Mutex::new(None));
        let pid_slot = Arc::clone(&observed_pid);
        let result = launch_packaged_computer_use_with_after_spawn(
            observation,
            Arc::clone(&state),
            move |pid| {
                *pid_slot.lock().expect("pid slot") = Some(pid);
                std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").expect("drift helper");
                std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
                    .expect("helper mode");
            },
        )
        .await;

        assert!(result.is_err());
        assert!(state.lock().expect("state").is_none());
        let pid = observed_pid.lock().expect("pid slot").expect("spawned pid");
        assert!(
            runtime_launcher::ProcessIdentity::observe(pid as i32)
                .expect("observe")
                .is_none(),
            "failed proof child must be observed gone before launch returns"
        );
    }

    #[tokio::test]
    async fn proof_failure_kills_term_ignoring_descendant_after_parent_exit() {
        let temp = tempfile::tempdir().expect("tempdir");
        let (observation, executable) = packaged_observation(
            &temp,
            b"#!/bin/sh\n(trap '' TERM; while :; do :; done) &\necho $! > descendant.pid\nexit 0\n",
        );
        let descendant_pid_path = observation.capsule_root.join("descendant.pid");
        let state = Arc::new(Mutex::new(None));
        let callback_pid_path = descendant_pid_path.clone();
        let result = launch_packaged_computer_use_with_after_spawn(
            observation,
            Arc::clone(&state),
            move |_| {
                let deadline = std::time::Instant::now() + Duration::from_secs(2);
                while !callback_pid_path.exists() && std::time::Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(10));
                }
                assert!(callback_pid_path.exists(), "descendant pid marker");
                std::fs::write(&executable, b"#!/bin/sh\nexit 0\n").expect("drift helper");
                std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
                    .expect("helper mode");
            },
        )
        .await;

        assert!(result.is_err());
        assert!(state.lock().expect("state").is_none());
        let descendant_pid = std::fs::read_to_string(descendant_pid_path)
            .expect("descendant pid")
            .trim()
            .parse::<i32>()
            .expect("numeric descendant pid");
        assert!(
            runtime_launcher::ProcessIdentity::observe(descendant_pid)
                .expect("observe descendant")
                .is_none(),
            "same-pgid TERM-ignoring descendant must be gone before launch returns"
        );
    }
}

// Remote private implementation.

impl private::Sealed for ExecutorStdioServerLauncher {}

impl ExecutorStdioServerLauncher {
    async fn launch_server(
        command: StdioServerCommand,
        exec_backend: Arc<dyn ExecBackend>,
        fallback_cwd: PathBuf,
    ) -> io::Result<StdioServerTransport> {
        let StdioServerCommand {
            program,
            args,
            env,
            env_vars,
            cwd,
        } = command;
        let program_name = program.to_string_lossy().into_owned();
        let envs = create_env_overlay_for_remote_mcp_server(env, &env_vars);
        let remote_env_vars = remote_mcp_env_var_names(&env_vars);
        // The executor protocol carries argv/env as UTF-8 strings. Local stdio can
        // accept arbitrary OsString values because it calls the OS directly; remote
        // stdio must reject non-Unicode command, argument, or environment data
        // before sending an executor request.
        let argv = Self::process_api_argv(&program, &args).map_err(io::Error::other)?;
        let env = Self::process_api_env(envs).map_err(io::Error::other)?;
        let process_id = ExecutorProcessTransport::next_process_id();
        // Start the MCP server process on the executor with raw pipes. `tty=false`
        // keeps stdout as a clean protocol stream, while `pipe_stdin=true` lets
        // rmcp write JSON-RPC requests after the process starts.
        let started = exec_backend
            .start(ExecParams {
                process_id,
                argv,
                cwd: cwd.unwrap_or(fallback_cwd),
                env_policy: Some(Self::remote_env_policy(&remote_env_vars)),
                env,
                tty: false,
                pipe_stdin: true,
                arg0: None,
            })
            .await
            .map_err(io::Error::other)?;

        let process =
            StdioServerProcessHandle::executor(program_name.clone(), Arc::clone(&started.process));
        Ok(StdioServerTransport {
            inner: StdioServerTransportInner::Executor(ExecutorProcessTransport::new(
                started.process,
                program_name,
            )),
            process,
        })
    }

    fn process_api_argv(program: &OsString, args: &[OsString]) -> Result<Vec<String>> {
        let mut argv = Vec::with_capacity(args.len() + 1);
        argv.push(Self::os_string_to_process_api_string(
            program.clone(),
            "command",
        )?);
        for arg in args {
            argv.push(Self::os_string_to_process_api_string(
                arg.clone(),
                "argument",
            )?);
        }
        Ok(argv)
    }

    fn process_api_env(env: HashMap<OsString, OsString>) -> Result<HashMap<String, String>> {
        env.into_iter()
            .map(|(key, value)| {
                Ok((
                    Self::os_string_to_process_api_string(key, "environment variable name")?,
                    Self::os_string_to_process_api_string(value, "environment variable value")?,
                ))
            })
            .collect()
    }

    fn os_string_to_process_api_string(value: OsString, label: &str) -> Result<String> {
        value
            .into_string()
            .map_err(|_| anyhow!("{label} must be valid Unicode for remote MCP stdio"))
    }

    fn remote_env_policy(remote_env_vars: &[String]) -> ExecEnvPolicy {
        let include_only = if remote_env_vars.is_empty() {
            Vec::new()
        } else {
            // `source = "remote"` means the value is read from the executor's
            // environment, not copied from Codex. Start from `All` only so the
            // named remote variable is available to the filter below; the
            // effective child env is still limited by `include_only`.
            crate::utils::DEFAULT_ENV_VARS
                .iter()
                .map(|name| (*name).to_string())
                .chain(remote_env_vars.iter().cloned())
                .collect()
        };
        ExecEnvPolicy {
            inherit: if remote_env_vars.is_empty() {
                ShellEnvironmentPolicyInherit::Core
            } else {
                ShellEnvironmentPolicyInherit::All
            },
            ignore_default_excludes: true,
            exclude: Vec::new(),
            r#set: HashMap::new(),
            include_only,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use protocol::config_types::EnvironmentVariablePattern;
    use protocol::config_types::ShellEnvironmentPolicy;
    use protocol::shell_environment;

    #[test]
    fn remote_env_policy_uses_core_env_without_remote_source_vars() {
        let policy = ExecutorStdioServerLauncher::remote_env_policy(&[]);

        assert_eq!(policy.inherit, ShellEnvironmentPolicyInherit::Core);
        assert!(policy.include_only.is_empty());
    }

    #[test]
    fn remote_env_policy_includes_remote_source_vars_without_full_env() {
        let policy = ExecutorStdioServerLauncher::remote_env_policy(&["REMOTE_TOKEN".to_string()]);

        assert_eq!(policy.inherit, ShellEnvironmentPolicyInherit::All);
        assert!(
            policy.include_only.contains(&"REMOTE_TOKEN".to_string()),
            "remote source var should be included in executor env policy"
        );
        assert!(
            policy
                .include_only
                .contains(&crate::utils::DEFAULT_ENV_VARS[0].to_string()),
            "remote default env vars should remain available"
        );
    }

    #[test]
    fn remote_env_policy_effectively_filters_unrequested_vars() {
        let exec_policy =
            ExecutorStdioServerLauncher::remote_env_policy(&["REMOTE_TOKEN".to_string()]);
        let policy = ShellEnvironmentPolicy {
            inherit: exec_policy.inherit,
            ignore_default_excludes: exec_policy.ignore_default_excludes,
            exclude: exec_policy
                .exclude
                .iter()
                .map(|pattern| EnvironmentVariablePattern::new_case_insensitive(pattern))
                .collect(),
            r#set: exec_policy.r#set,
            include_only: exec_policy
                .include_only
                .iter()
                .map(|pattern| EnvironmentVariablePattern::new_case_insensitive(pattern))
                .collect(),
            use_profile: false,
        };

        let env = shell_environment::create_env_from_vars(
            [
                ("PATH".to_string(), "/remote/bin".to_string()),
                ("REMOTE_TOKEN".to_string(), "remote-secret".to_string()),
                (
                    "UNREQUESTED_SECRET".to_string(),
                    "must-not-pass".to_string(),
                ),
            ],
            &policy,
            /*thread_id*/ None,
        );

        assert_eq!(env.get("PATH").map(String::as_str), Some("/remote/bin"));
        assert_eq!(
            env.get("REMOTE_TOKEN").map(String::as_str),
            Some("remote-secret")
        );
        assert!(!env.contains_key("UNREQUESTED_SECRET"));
    }
}
