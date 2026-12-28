use crate::LauncherError;
use crate::Result;
use crate::SelectCandidateRequest;
use crate::capsule::CapsuleRecord;
use crate::capsule::CapsuleTarget;
use crate::capsule::XattrPolicy;
use crate::capsule::gc_unreferenced_external_artifacts;
use crate::capsule::import_incoming;
use crate::capsule::load_and_verify_capsule_with_policy;
use crate::capsule::verify_record_for_spawn;
use crate::control::CapsuleRef;
use crate::control::ControlPaths;
use crate::control::ControlState;
use crate::control::DirectChild;
use crate::control::LastDiagnostic;
use crate::control::SelectedRuntime;
use crate::control::StateLock;
use crate::control::load_unlocked;
use crate::control::update_locked;
use crate::migration::migrate_legacy_state;
use crate::process::ProcessIdentity;
use crate::process::TerminationPolicy;
use crate::process::terminate_owned_group;
use crate::process::wait_without_reaping;
use crate::process::group_is_gone;
use crate::seed::discover_seed;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::process::Stdio;
use std::time::Duration;

const REQUEST_SCHEMA_VERSION: u32 = 1;
const RETRY_INITIAL_DELAY: Duration = Duration::from_millis(100);
const RETRY_MAX_DELAY: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub struct LauncherPaths {
    pub root: PathBuf,
    pub control: ControlPaths,
    pub executor_lock: PathBuf,
    pub failure_evidence: PathBuf,
}

impl LauncherPaths {
    pub fn new(root: PathBuf) -> Self {
        Self {
            control: ControlPaths::new(root.clone()),
            executor_lock: root.join("executor.lock"),
            failure_evidence: root.join("failure-evidence.json"),
            root,
        }
    }

    fn ensure(&self) -> Result<()> {
        self.control.ensure()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RunOutcome {
    Exited(i32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SuperviseCycleOutcome {
    Continue,
    Stopped,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub control: ControlState,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectCandidateResult {
    pub activation_id: String,
    pub release_id: String,
    pub control: ControlState,
}

struct ExecutorLease {
    _file: File,
}

enum LaunchAttemptOutcome {
    FailedBeforeRunning(LauncherError),
    RanThenExited(ExitStatus),
}

impl LaunchAttemptOutcome {
    fn allows_candidate_fallback(&self) -> bool {
        matches!(self, Self::FailedBeforeRunning(_))
    }
}

impl ExecutorLease {
    fn acquire(path: &Path) -> Result<Self> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .mode(0o600)
            .custom_flags(libc::O_CLOEXEC | libc::O_NOFOLLOW)
            .open(path)
            .map_err(|error| crate::io_error(format!("open {}", path.display()), error))?;
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let error = std::io::Error::last_os_error();
            return if matches!(
                error.raw_os_error(),
                Some(code) if code == libc::EWOULDBLOCK || code == libc::EAGAIN
            ) {
                Err(LauncherError::Conflict(
                    "another Runtime Capsule Launcher is active".to_string(),
                ))
            } else {
                Err(crate::io_error(format!("lock {}", path.display()), error))
            };
        }
        Ok(Self { _file: file })
    }
}

pub fn select_candidate(
    paths: &LauncherPaths,
    request: SelectCandidateRequest,
) -> Result<SelectCandidateResult> {
    validate_select_candidate(&request)?;
    let _lock = StateLock::acquire(&paths.control)?;
    load_unlocked(&paths.control)?.ok_or_else(|| {
        LauncherError::Conflict(
            "run must initialize the trusted Seed before selecting a candidate".to_string(),
        )
    })?;
    let candidate = capsule_ref(&import_incoming(
        &paths.root,
        &request.activation_id,
        &request.target,
    )?);
    let release_id = candidate.release_id.clone();
    let control = update_locked(&paths.control, |state| {
        apply_selected_candidate(state, &candidate);
        state.last_diagnostic = None;
        Ok(())
    })?;
    drop(_lock);
    gc_unreferenced_external_artifacts_at_safe_boundary(paths);
    Ok(SelectCandidateResult {
        activation_id: request.activation_id,
        release_id,
        control,
    })
}

pub fn status(paths: &LauncherPaths) -> Result<Status> {
    let control = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state is not initialized".to_string()))?;
    Ok(Status { control })
}

pub fn run(
    paths: &LauncherPaths,
    outer_bundle: &Path,
    target: CapsuleTarget,
    launcher_path: &Path,
) -> Result<RunOutcome> {
    paths.ensure()?;
    let _executor = ExecutorLease::acquire(&paths.executor_lock)?;
    let (seed, _) = discover_seed(outer_bundle, &target)?;
    let mut retry_delay = RETRY_INITIAL_DELAY;
    loop {
        match migrate_legacy_state(&paths.control).and_then(|_| {
            ControlState::load_or_initialize(&paths.control, seed.clone()).map(|_| ())
        }) {
            Ok(()) => break,
            Err(error) => {
                best_effort_diagnostic(
                    paths,
                    "unknown",
                    "control_initialize_retry",
                    &error.to_string(),
                );
                std::thread::sleep(retry_delay);
                retry_delay = next_retry_delay(retry_delay);
            }
        }
    }
    best_effort_rebind_seed(paths, seed.clone());
    retry_delay = RETRY_INITIAL_DELAY;
    loop {
        match supervise_cycle(paths, &target, launcher_path, &seed.capsule) {
            Ok(SuperviseCycleOutcome::Continue) => retry_delay = RETRY_INITIAL_DELAY,
            Ok(SuperviseCycleOutcome::Stopped) => return Ok(RunOutcome::Exited(0)),
            Err(error) => {
                best_effort_diagnostic(paths, "unknown", "supervisor_retry", &error.to_string());
                std::thread::sleep(retry_delay);
                retry_delay = next_retry_delay(retry_delay);
            }
        }
    }
}

fn supervise_cycle(
    paths: &LauncherPaths,
    target: &CapsuleTarget,
    launcher_path: &Path,
    verified_seed: &CapsuleRef,
) -> Result<SuperviseCycleOutcome> {
    stop_persisted_direct_child(paths)?;
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    let origin_release_id = state.selected.capsule().release_id.clone();
    let candidates = launch_candidates(&state);
    let mut last_error = None;

    for candidate in candidates {
        // Match the seed verified by discover_seed, not a path or a label from control.json.
        let policy = if &candidate == verified_seed {
            XattrPolicy::BundledSeed
        } else {
            XattrPolicy::Strict
        };
        let outcome = launch_and_wait(
            paths,
            &origin_release_id,
            &candidate,
            target,
            launcher_path,
            policy,
        );
        if outcome.allows_candidate_fallback() {
            if let LaunchAttemptOutcome::FailedBeforeRunning(error) = outcome {
                best_effort_diagnostic(
                    paths,
                    &candidate.release_id,
                    "payload_spawn_failed",
                    &error.to_string(),
                );
                last_error = Some(error);
            }
            continue;
        }
        match outcome {
            LaunchAttemptOutcome::FailedBeforeRunning(_) => unreachable!(),
            LaunchAttemptOutcome::RanThenExited(status) => {
                best_effort_clear_direct_child(paths, None);
                // The owned leader has been reaped and its full group is gone.
                // A clean exit stops supervision even if selection changed;
                // the selected Capsule remains available for the next launch.
                if status.success() {
                    return Ok(SuperviseCycleOutcome::Stopped);
                }
                let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                    LauncherError::Conflict("control state disappeared".to_string())
                })?;
                if selection_changed_since_candidate(&latest, &candidate) {
                    return Ok(SuperviseCycleOutcome::Continue);
                }
                best_effort_diagnostic(
                    paths,
                    &candidate.release_id,
                    exit_diagnostic_code(status),
                    &format!("long-running payload exited unexpectedly: {status}"),
                );
                return Err(LauncherError::Launch(format!(
                    "payload {} exited unexpectedly: {status}",
                    candidate.release_id
                )));
            }
        }
    }

    Err(last_error.unwrap_or_else(|| {
        LauncherError::Launch("no verified Runtime Capsule was available".to_string())
    }))
}

fn selection_changed_since_candidate(state: &ControlState, candidate: &CapsuleRef) -> bool {
    state.selected.capsule().release_id != candidate.release_id
}

fn launch_candidates(state: &ControlState) -> Vec<CapsuleRef> {
    let mut candidates = Vec::new();
    let mut seen = BTreeSet::new();
    let previous = matches!(state.selected, SelectedRuntime::External { .. })
        .then_some(state.external_previous.as_ref())
        .flatten();
    for candidate in [
        Some(state.selected.capsule()),
        previous,
        Some(&state.trusted_seed.capsule),
    ]
    .into_iter()
    .flatten()
    {
        if seen.insert(candidate.release_id.clone()) {
            candidates.push(candidate.clone());
        }
    }
    candidates
}

fn apply_selected_candidate(state: &mut ControlState, candidate: &CapsuleRef) {
    if state.external_current.as_ref() != Some(candidate) {
        state.external_previous = state
            .external_current
            .take()
            .filter(|current| current.release_id != candidate.release_id);
        state.external_current = Some(candidate.clone());
    }
    state.selected = SelectedRuntime::external(candidate.clone());
}

fn launch_and_wait(
    paths: &LauncherPaths,
    origin_release_id: &str,
    capsule: &CapsuleRef,
    target: &CapsuleTarget,
    launcher_path: &Path,
    policy: XattrPolicy,
) -> LaunchAttemptOutcome {
    let record = match load_and_verify_capsule_with_policy(&capsule.root, target, policy) {
        Ok(record) => record,
        Err(error) => return LaunchAttemptOutcome::FailedBeforeRunning(error),
    };
    if record.release_id != capsule.release_id {
        return LaunchAttemptOutcome::FailedBeforeRunning(LauncherError::InvalidArtifact(format!(
            "verified release {} does not match selected release {}",
            record.release_id, capsule.release_id
        )));
    }
    let verified = match verify_record_for_spawn(&record, target, policy) {
        Ok(verified) => verified,
        Err(error) => return LaunchAttemptOutcome::FailedBeforeRunning(error),
    };
    let mut command = std::process::Command::new(&verified.executable);
    command
        .process_group(0)
        .args(&verified.manifest.launch.arguments)
        .env_clear()
        .envs(build_payload_environment(
            paths,
            launcher_path,
            &verified.root,
            &verified.release_id,
            &verified.manifest.target,
        ))
        .stdin(Stdio::null());
    if let Some(cwd) = &verified.cwd {
        command.current_dir(cwd);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return LaunchAttemptOutcome::FailedBeforeRunning(crate::io_error(
                format!("launch {}", verified.executable.display()),
                error,
            ));
        }
    };
    // std::process::Child owns wait/reap; it has no background reaper.
    // Keep even an immediately exiting child unreaped to pin PID and PGID.
    let pid = child.id() as i32;
    let identity = loop {
        match ProcessIdentity::observe(pid) {
            Ok(Some(identity)) => break identity,
            result => {
                best_effort_diagnostic(paths, &capsule.release_id, "payload_identity_unproven",
                    &format!("cannot safely clean or replace unreaped payload {pid}: {result:?}"));
                std::thread::sleep(RETRY_MAX_DELAY);
            }
        }
    };
    #[cfg(test)]
    crate::process::record_test_group(identity);
    match persist_running_selection_and_child(paths, origin_release_id, capsule, identity) {
        Ok(true) => {}
        Ok(false) => {
            let status = wait_owned_child(paths, capsule, identity, &mut child);
            return LaunchAttemptOutcome::RanThenExited(status);
        }
        Err(error) => {
            let status = wait_owned_child(paths, capsule, identity, &mut child);
            best_effort_clear_direct_child(paths, Some(identity));
            if status.success() {
                return LaunchAttemptOutcome::RanThenExited(status);
            }
            return LaunchAttemptOutcome::FailedBeforeRunning(error);
        }
    }
    loop {
        match wait_without_reaping(pid) {
            Ok(()) => break,
            Err(error) => {
                best_effort_diagnostic(paths, &capsule.release_id, "payload_wait_failed", &error.to_string());
                std::thread::sleep(RETRY_MAX_DELAY);
            }
        }
    }
    LaunchAttemptOutcome::RanThenExited(wait_owned_child(paths, capsule, identity, &mut child))
}

fn persist_running_selection_and_child(
    paths: &LauncherPaths,
    origin_release_id: &str,
    capsule: &CapsuleRef,
    identity: ProcessIdentity,
) -> Result<bool> {
    let _lock = StateLock::acquire(&paths.control)?;
    let current = load_unlocked(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    if current.selected.capsule().release_id != origin_release_id {
        return Ok(false);
    }
    let mut applied = false;
    update_locked(&paths.control, |state| {
        applied = apply_running_candidate_if_origin(state, origin_release_id, capsule, identity);
        Ok(())
    })?;
    Ok(applied)
}

fn apply_running_candidate_if_origin(
    state: &mut ControlState,
    origin_release_id: &str,
    capsule: &CapsuleRef,
    identity: ProcessIdentity,
) -> bool {
    if state.selected.capsule().release_id != origin_release_id {
        return false;
    }
    apply_running_candidate(state, capsule, identity);
    true
}

fn wait_owned_child(
    paths: &LauncherPaths, capsule: &CapsuleRef, identity: ProcessIdentity,
    child: &mut std::process::Child,
) -> ExitStatus {
    // No candidate fallback/retry until this gate succeeds. Retaining the
    // unreaped leader guards every negative-PGID signal against PID reuse.
    loop {
        match terminate_owned_group(identity, TerminationPolicy::default()) {
            Ok(()) => break,
            Err(error) => {
                best_effort_diagnostic(paths, &capsule.release_id, "payload_group_cleanup_failed", &error.to_string());
                std::thread::sleep(RETRY_MAX_DELAY);
            }
        }
    }
    let status = loop {
        match child.wait() {
            Ok(status) => break status,
            Err(error) => {
                best_effort_diagnostic(paths, &capsule.release_id, "payload_reap_failed", &error.to_string());
                std::thread::sleep(RETRY_MAX_DELAY);
            }
        }
    };
    // After reaping the pinned leader, require full group disappearance too.
    // This phase never sends signals: a subsequently reused PGID is not ours.
    loop {
        match group_is_gone(identity.pid) {
            Ok(true) => return status,
            result => {
                best_effort_diagnostic(paths, &capsule.release_id, "payload_group_not_reaped", &format!("{result:?}"));
                std::thread::sleep(RETRY_MAX_DELAY);
            }
        }
    }
}

fn apply_running_candidate(
    state: &mut ControlState,
    capsule: &CapsuleRef,
    identity: ProcessIdentity,
) {
    if capsule == &state.trusted_seed.capsule {
        state.selected = SelectedRuntime::seed(capsule.clone());
    } else {
        let failed_current = state
            .external_current
            .replace(capsule.clone())
            .filter(|current| current.release_id != capsule.release_id);
        if let Some(failed_current) = failed_current {
            state.external_previous = Some(failed_current);
        }
        state.selected = SelectedRuntime::external(capsule.clone());
    }
    state.direct_child = Some(DirectChild {
        release_id: capsule.release_id.clone(),
        identity,
    });
}

fn stop_persisted_direct_child(paths: &LauncherPaths) -> Result<()> {
    let child = ControlState::load(&paths.control)?.and_then(|state| state.direct_child);
    if let Some(child) = child {
        if child.identity.is_alive().map_err(|error| crate::io_error("observe prior payload", error))? {
            // This is not our child, so we cannot pin it with WNOWAIT. Do not
            // signal a guessed group or overlap a still-live prior executor.
            return Err(LauncherError::Conflict("prior payload still alive; replacement blocked".to_string()));
        }
        // No owned group was created in this executor. Preserve the existing
        // stale-identity recovery without ever signalling the stale PID/PGID.
        best_effort_clear_direct_child(paths, Some(child.identity));
    }
    Ok(())
}

fn best_effort_clear_direct_child(paths: &LauncherPaths, expected: Option<ProcessIdentity>) {
    let Ok(_lock) = StateLock::acquire(&paths.control) else {
        return;
    };
    let _ = update_locked(&paths.control, |state| {
        if expected.is_none()
            || state
                .direct_child
                .as_ref()
                .is_some_and(|child| Some(child.identity) == expected)
        {
            state.direct_child = None;
        }
        Ok(())
    });
}

fn best_effort_rebind_seed(paths: &LauncherPaths, seed: crate::TrustedSeed) {
    let Ok(_lock) = StateLock::acquire(&paths.control) else {
        return;
    };
    let _ = update_locked(&paths.control, |state| {
        let seed_is_selected = matches!(state.selected, SelectedRuntime::Seed { .. });
        state.trusted_seed = seed.clone();
        if seed_is_selected {
            state.selected = SelectedRuntime::seed(seed.capsule.clone());
        }
        Ok(())
    });
}

fn best_effort_diagnostic(paths: &LauncherPaths, release_id: &str, code: &str, message: &str) {
    let diagnostic = LastDiagnostic {
        release_id: if release_id.is_empty() {
            "unknown".to_string()
        } else {
            release_id.chars().take(256).collect()
        },
        code: code.chars().take(128).collect(),
        message: message.chars().take(2048).collect(),
        occurred_at: rfc3339_now(),
    };
    if let Ok(_lock) = StateLock::acquire(&paths.control) {
        let _ = update_locked(&paths.control, |state| {
            state.last_diagnostic = Some(diagnostic.clone());
            Ok(())
        });
    }
    let _ = crate::control::write_json_atomic(&paths.failure_evidence, &diagnostic);
}

fn gc_unreferenced_external_artifacts_at_safe_boundary(paths: &LauncherPaths) {
    let Ok(_lock) = StateLock::acquire(&paths.control) else {
        return;
    };
    let Ok(Some(state)) = load_unlocked(&paths.control) else {
        return;
    };
    let artifacts = paths.root.join("artifacts");
    let mut protected = BTreeSet::new();
    for capsule in [
        state.external_current.as_ref(),
        state.external_previous.as_ref(),
        Some(state.selected.capsule()),
    ]
    .into_iter()
    .flatten()
    {
        if let Some(digest) = canonical_artifact_digest(&artifacts, capsule) {
            protected.insert(digest);
        }
    }
    let _ = gc_unreferenced_external_artifacts(&paths.root, &protected);
    // Orphaned `incoming/<activation>` trees (never selected) and stale import
    // receipts share this lock-protected boundary, so no import/select races
    // the cleanup. Errors are swallowed like the artifact GC above.
    let _ = crate::capsule::gc_orphaned_incoming(&paths.root, &protected);
}

fn canonical_artifact_digest(artifacts: &Path, capsule: &CapsuleRef) -> Option<String> {
    let digest = capsule.release_id.strip_prefix("sha256:")?;
    if !is_content_digest(digest) || capsule.root != artifacts.join(digest) {
        return None;
    }
    Some(digest.to_string())
}

fn is_content_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn build_payload_environment(
    paths: &LauncherPaths,
    launcher_path: &Path,
    capsule_root: &Path,
    release_id: &str,
    target: &CapsuleTarget,
) -> std::collections::BTreeMap<String, String> {
    build_payload_environment_with(paths, launcher_path, capsule_root, release_id, target, |key| {
        std::env::var_os(key)
    })
}

fn build_payload_environment_with(
    paths: &LauncherPaths,
    launcher_path: &Path,
    capsule_root: &Path,
    release_id: &str,
    target: &CapsuleTarget,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> std::collections::BTreeMap<String, String> {
    const ALLOWLIST: [&str; 24] = [
        "HOME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "LOGNAME",
        "MORPHEUS_COMPUTER_USE_DISABLED",
        "MORPHEUS_HOME",
        // Client update configuration (electron/clientUpdateFeed.cjs reads
        // these from the payload environment). Without them the installed
        // payload always falls back to the dev signing authority and the
        // default feed, ignoring explicit overrides.
        "MORPHEUS_CLIENT_UPDATE_AUTHORITY",
        "MORPHEUS_CLIENT_UPDATE_ENABLED",
        "MORPHEUS_CLIENT_UPDATE_FEED_URL",
        "MORPHEUS_CLIENT_VERSION",
        "MORPHEUS_UPDATE_FEED_URL",
        "MORPHEUS_UPDATE_SIGNING_AUTHORITY",
        "PATH",
        "SHELL",
        "SSH_AUTH_SOCK",
        "TMPDIR",
        "USER",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_RUNTIME_DIR",
        "XDG_STATE_HOME",
        "__CF_USER_TEXT_ENCODING",
    ];
    let mut environment = std::collections::BTreeMap::new();
    for key in ALLOWLIST {
        if let Some(value) = lookup(key) {
            environment.insert(key.to_string(), value.to_string_lossy().into_owned());
        }
    }
    environment.insert(
        "RUNTIME_CAPSULE_LAUNCHER_HOME".to_string(),
        paths.root.to_string_lossy().into_owned(),
    );
    environment.insert(
        "RUNTIME_CAPSULE_LAUNCHER_PATH".to_string(),
        launcher_path.to_string_lossy().into_owned(),
    );
    environment.insert(
        "RUNTIME_CAPSULE_ROOT".to_string(),
        capsule_root.to_string_lossy().into_owned(),
    );
    environment.insert(
        "RUNTIME_CAPSULE_RELEASE_ID".to_string(),
        release_id.to_string(),
    );
    environment.insert(
        "RUNTIME_CAPSULE_FAILURE_EVIDENCE_PATH".to_string(),
        paths.failure_evidence.to_string_lossy().into_owned(),
    );
    environment.insert("RUNTIME_CAPSULE_TARGET_OS".to_string(), target.os.clone());
    environment.insert(
        "RUNTIME_CAPSULE_TARGET_ARCH".to_string(),
        target.arch.clone(),
    );
    environment
}

fn capsule_ref(record: &CapsuleRecord) -> CapsuleRef {
    CapsuleRef {
        release_id: record.release_id.clone(),
        root: record.root.clone(),
        entrypoint: record.executable.clone(),
        metadata: serde_json::Value::Null,
    }
}

fn validate_select_candidate(request: &SelectCandidateRequest) -> Result<()> {
    if request.schema_version != REQUEST_SCHEMA_VERSION || request.activation_id.trim().is_empty() {
        return Err(LauncherError::InvalidRequest(
            "select-candidate request has invalid schemaVersion or activationId".to_string(),
        ));
    }
    Ok(())
}

fn exit_diagnostic_code(status: ExitStatus) -> &'static str {
    if status.signal().is_some() {
        "payload_exit_signal"
    } else {
        "payload_exit_code"
    }
}

fn next_retry_delay(current: Duration) -> Duration {
    current
        .checked_mul(2)
        .unwrap_or(RETRY_MAX_DELAY)
        .min(RETRY_MAX_DELAY)
}

fn rfc3339_now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capsule::load_and_verify_capsule;
    use std::os::unix::fs::PermissionsExt;
    use sha2::{Digest, Sha256};

    fn isolated_capsule(root: &Path, script: &str) -> (CapsuleRef, CapsuleTarget) {
        use crate::capsule::{CapsuleEntry, CapsuleLaunch, CapsuleManifest, CapsuleProcessSupervision};
        std::fs::create_dir_all(root).expect("capsule dir");
        std::fs::set_permissions(root, std::fs::Permissions::from_mode(0o755)).expect("mode");
        std::fs::write(root.join("run"), script).expect("script");
        std::fs::set_permissions(root.join("run"), std::fs::Permissions::from_mode(0o755)).expect("mode");
        let target = CapsuleTarget { os: std::env::consts::OS.into(), arch: std::env::consts::ARCH.into() };
        let mut manifest = CapsuleManifest {
            schema_version: 2, release_id: String::new(), target: target.clone(),
            launch: CapsuleLaunch { executable: "run".into(), arguments: vec![], cwd: None },
            process_supervision: CapsuleProcessSupervision {
                contract: "cooperative-observed-v1".into(),
                prohibited_behaviors: ["daemonize", "double-fork", "setsid", "process-group-escape"]
                    .into_iter().map(String::from).collect(),
            },
            entries: vec![CapsuleEntry::File {
                path: "run".into(), sha256: format!("{:x}", Sha256::digest(script.as_bytes())), executable: true,
            }],
            metadata: serde_json::Value::Null,
        };
        manifest.release_id = crate::compute_release_id(&manifest).expect("release");
        std::fs::write(root.join("capsule.json"), serde_json::to_vec(&manifest).expect("json")).expect("manifest");
        let record = load_and_verify_capsule(root, &target).expect("verified fixture");
        (capsule_ref(&record), target)
    }

    fn initialize_isolated(paths: &LauncherPaths, candidate: &CapsuleRef) {
        paths.ensure().expect("paths");
        ControlState::load_or_initialize(&paths.control, crate::TrustedSeed {
            capsule: candidate.clone(), trust_anchor: candidate.root.clone(), metadata: serde_json::Value::Null,
        }).expect("control");
    }

    fn preserve_test_evidence(name: &str, root: &Path) {
        if let Some(out) = std::env::var_os("R330_TEST_OUTPUT") {
            let out = PathBuf::from(out).join(name);
            for relative in ["old/run", "old/capsule.json", "new/run", "new/capsule.json",
                "capsule/run", "capsule/capsule.json", "started", "grandchild",
                "state/control.json", "state/failure-evidence.json",
                "state/failure-evidence.json.main-fatal.json", "electron/exit.json", "electron/starts"] {
                let from = root.join(relative);
                if from.exists() {
                    let to = out.join(relative);
                    std::fs::create_dir_all(to.parent().expect("parent")).expect("evidence dir");
                    std::fs::copy(from, to).expect("persist test evidence");
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn only_the_discovered_seed_gets_download_metadata_compatibility() {
        let temp = tempfile::tempdir().expect("isolated state");
        let paths = LauncherPaths::new(temp.path().join("state"));
        let script = "#!/bin/sh\nexit 0\n";
        let (seed, target) = isolated_capsule(&temp.path().join("seed"), script);
        let (other, _) = isolated_capsule(&temp.path().join("other"), script);
        assert_eq!(seed.release_id, other.release_id);
        initialize_isolated(&paths, &seed);
        let output = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine", "0083;00000000;Fixture;"])
            .arg(seed.root.join("capsule.json"))
            .output()
            .expect("tag manifest");
        assert!(output.status.success(), "{output:?}");

        // The persisted seed label and a matching release ID alone are insufficient.
        let launcher = Path::new("/isolated/test-launcher");
        let err = supervise_cycle(&paths, &target, launcher, &other).expect_err("different root");
        assert!(err.to_string().contains("com.apple.quarantine"));
        assert_eq!(
            supervise_cycle(&paths, &target, launcher, &seed).expect("verified seed"),
            SuperviseCycleOutcome::Stopped
        );
    }

    #[test]
    fn production_cycle_cleans_descendants_before_retry_and_selected_replacement() {
        // This invokes real manifest verification, spawn, wait and control state.
        // It creates no installed app and never reads the real Launcher state.
        for ending in ["exit 0", "exit 1", "kill -KILL $$", "while :; do /bin/sleep 1; done"] {
            let temp = tempfile::tempdir().expect("isolated state");
            let marker = temp.path().join("started");
            let grandchild = temp.path().join("grandchild");
            let script = format!(
                "#!/bin/sh\n/bin/sh -c 'trap \"\" TERM; /bin/sh -c '\\''trap \"\" TERM; echo $$ > \"{}\"; while :; do /bin/sleep 1; done'\\'' & wait' &\nwhile [ ! -s '{}' ]; do /bin/sleep 0.01; done\necho $$ >> '{}'\n{}\n",
                grandchild.display(), grandchild.display(), marker.display(), ending
            );
            let (candidate, target) = isolated_capsule(&temp.path().join("old"), &script);
            let (replacement, _) = isolated_capsule(&temp.path().join("new"), "#!/bin/sh\nexit 0\n");
            let paths = LauncherPaths::new(temp.path().join("state"));
            initialize_isolated(&paths, &candidate);
            let control = paths.control.clone();
            let marker_copy = marker.clone();
            let replacement_copy = replacement.clone();
            let changes_selection = ending.starts_with("while");
            let observer = std::thread::spawn(move || {
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                while !marker_copy.exists() {
                    assert!(std::time::Instant::now() < deadline, "spawn marker deadline");
                    std::thread::sleep(Duration::from_millis(5));
                }
                let pid: i32 = std::fs::read_to_string(&marker_copy).expect("marker").trim().parse().expect("pid");
                if changes_selection {
                    // Mirror select_candidate: every control mutation holds the
                    // state lock, so the observer cannot interleave with the
                    // supervisor's own post-spawn registration write and lose
                    // the replacement selection.
                    let _lock = StateLock::acquire(&control).expect("hold selection lock");
                    update_locked(&control, |state| {
                        apply_selected_candidate(state, &replacement_copy); Ok(())
                    }).expect("select replacement");
                    assert_eq!(unsafe { libc::kill(pid, libc::SIGKILL) }, 0);
                }
                pid
            });
            let result = supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate);
            let pid = observer.join().expect("observer");
            assert!(group_is_gone(pid).expect("old group gone before cycle returns"));
            assert_eq!(unsafe { libc::kill(libc::getpid(), 0) }, 0, "runner survived");
            if changes_selection {
                assert_eq!(result.expect("selection change"), SuperviseCycleOutcome::Continue);
                assert_eq!(ControlState::load(&paths.control).expect("state").expect("control").selected.capsule(), &replacement);
                assert_eq!(
                    supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate).expect("replacement clean exit"),
                    SuperviseCycleOutcome::Stopped
                );
            } else if ending == "exit 0" {
                assert_eq!(result.expect("normal exit stops"), SuperviseCycleOutcome::Stopped);
                let state = ControlState::load(&paths.control).expect("state").expect("control");
                assert!(state.direct_child.is_none());
                assert!(state.last_diagnostic.is_none());
                assert_eq!(std::fs::read_to_string(&marker).expect("single start").lines().count(), 1);
                // A later manual invocation starts normally: there is no sticky quit state.
                std::fs::remove_file(&grandchild).expect("reset readiness for manual launch");
                assert_eq!(
                    supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate).expect("manual launch"),
                    SuperviseCycleOutcome::Stopped
                );
                assert_eq!(std::fs::read_to_string(&marker).expect("manual start").lines().count(), 2);
            } else {
                result.expect_err("nonzero and signal exits retain retry policy");
                std::fs::remove_file(&grandchild).expect("reset readiness for second cycle");
                supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate).expect_err("retry runs after old cleanup");
                assert_eq!(std::fs::read_to_string(&marker).expect("two starts").lines().count(), 2);
            }
            preserve_test_evidence(
                if changes_selection { "selection-hang" } else if ending == "exit 0" { "normal-stop" }
                else if ending == "exit 1" { "fatal-retry" } else { "killed-retry" },
                temp.path()
            );
        }
    }

    #[test]
    fn completed_exit_status_survives_pre_registration_selection_or_persistence_failure() {
        for persistence_failure in [false, true] {
            for exit_code in [0, 1] {
                let temp = tempfile::tempdir().expect("isolated registration race");
                let paths = LauncherPaths::new(temp.path().join("state"));
                let marker = temp.path().join("started");
                let script = format!(
                    "#!/bin/sh\n/bin/sleep 30 &\necho $$ > '{}'\nexit {exit_code}\n",
                    marker.display(),
                );
                let (candidate, target) = isolated_capsule(&temp.path().join("old"), &script);
                let (replacement, _) =
                    isolated_capsule(&temp.path().join("new"), "#!/bin/sh\nexit 0\n");
                initialize_isolated(&paths, &candidate);
                let control = paths.control.clone();
                let (locked_tx, locked_rx) = std::sync::mpsc::channel();
                let observer = std::thread::spawn(move || {
                    let _lock = StateLock::acquire(&control).expect("hold registration lock");
                    let mut pid = None;
                    let update = update_locked(&control, |state| {
                        // Hold the real registration lock until the owned leader
                        // has exited, without reaping it or inventing a runtime hook.
                        locked_tx.send(()).expect("registration blocked");
                        let deadline = std::time::Instant::now() + Duration::from_secs(5);
                        let observed = loop {
                            assert!(std::time::Instant::now() < deadline, "spawn deadline");
                            if let Ok(contents) = std::fs::read_to_string(&marker)
                                && let Ok(value) = contents.trim().parse::<i32>()
                            {
                                break value;
                            }
                            std::thread::sleep(Duration::from_millis(5));
                        };
                        pid = Some(observed);
                        wait_without_reaping(observed).expect("observe owned leader exit");
                        if persistence_failure {
                            std::fs::write(&control.control, b"{}")
                                .expect("inject invalid fixture state");
                            return Err(LauncherError::Conflict(
                                "injected registration failure".into(),
                            ));
                        }
                        apply_selected_candidate(state, &replacement);
                        Ok(())
                    });
                    assert_eq!(update.is_err(), persistence_failure);
                    pid.expect("observed child")
                });
                locked_rx
                    .recv_timeout(Duration::from_secs(5))
                    .expect("lock admission");
                let outcome = launch_and_wait(
                    &paths,
                    &candidate.release_id,
                    &candidate,
                    &target,
                    Path::new("/isolated/test-launcher"),
                    XattrPolicy::Strict,
                );
                let pid = observer.join().expect("registration observer");
                assert!(group_is_gone(pid).expect("cleanup completes before outcome"));
                match outcome {
                    LaunchAttemptOutcome::RanThenExited(status) => {
                        assert_eq!(status.code(), Some(exit_code))
                    }
                    LaunchAttemptOutcome::FailedBeforeRunning(_)
                        if persistence_failure && exit_code != 0 => {}
                    _ => panic!("completed status was lost"),
                }
                if !persistence_failure {
                    let state = ControlState::load(&paths.control)
                        .expect("state")
                        .expect("control");
                    assert_ne!(state.selected.capsule().release_id, candidate.release_id);
                }
            }
        }
    }
    #[test]
    fn production_launcher_retries_real_electron_fatal_with_durable_original_stack() {
        let (Ok(electron), Ok(fixture)) = (
            std::env::var("R330_ELECTRON"), std::env::var("R330_ELECTRON_FIXTURE")
        ) else {
            eprintln!("real Electron fixture requires explicit R330_ELECTRON and R330_ELECTRON_FIXTURE");
            return;
        };
        let temp = tempfile::tempdir().expect("isolated Electron Launcher");
        let out = temp.path().join("electron");
        std::fs::create_dir(&out).expect("output");
        let quote = |value: &str| format!("'{}'", value.replace('\'', "'\\''"));
        let script = format!(
            "#!/bin/sh\nexport R330_OUTPUT={}\nexport R330_MODE=runtime\necho $$ >> {}/starts\nexec {} {} -ApplePersistenceIgnoreState YES\n",
            quote(out.to_str().expect("utf8")), quote(out.to_str().expect("utf8")), quote(&electron), quote(&fixture)
        );
        let (candidate, target) = isolated_capsule(&temp.path().join("capsule"), &script);
        let paths = LauncherPaths::new(temp.path().join("state"));
        initialize_isolated(&paths, &candidate);
        for count in 1..=2 {
            supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate).expect_err("fatal requires retry");
            let starts = std::fs::read_to_string(out.join("starts")).expect("starts");
            assert_eq!(starts.lines().count(), count);
            for pid in starts.lines().map(|line| line.parse().expect("pid")) {
                assert!(group_is_gone(pid).expect("prior Electron group gone"));
            }
            let evidence: serde_json::Value = serde_json::from_slice(
                &std::fs::read(paths.root.join("failure-evidence.json.main-fatal.json")).expect("original durable stack")
            ).expect("json");
            assert_eq!(evidence["releaseId"], candidate.release_id);
            assert!(evidence["message"].as_str().expect("stack").contains("R330 runtime original stack"));
            let exit: serde_json::Value = serde_json::from_slice(&std::fs::read(out.join("exit.json")).expect("exit facts")).expect("json");
            assert_eq!(exit["dialogs"], 0);
            assert_eq!(exit["code"], 1);
        }
        preserve_test_evidence("real-electron-retry", temp.path());
    }

    #[test]
    fn payload_environment_supplies_owned_failure_path_and_release() {
        let paths = LauncherPaths::new(PathBuf::from("/isolated/state"));
        let environment = build_payload_environment(&paths, Path::new("/isolated/launcher"),
            Path::new("/isolated/capsule"), "sha256:owned-release",
            &CapsuleTarget { os: "macos".into(), arch: "aarch64".into() });
        assert_eq!(environment["RUNTIME_CAPSULE_FAILURE_EVIDENCE_PATH"], "/isolated/state/failure-evidence.json");
        assert_eq!(environment["RUNTIME_CAPSULE_RELEASE_ID"], "sha256:owned-release");
    }

    #[test]
    fn payload_environment_passes_through_computer_use_disable_switch() {
        const VAR: &str = "MORPHEUS_COMPUTER_USE_DISABLED";
        let paths = LauncherPaths::new(PathBuf::from("/isolated/state"));
        let target = CapsuleTarget { os: "macos".into(), arch: "aarch64".into() };

        let absent = build_payload_environment_with(&paths, Path::new("/isolated/launcher"),
            Path::new("/isolated/capsule"), "sha256:owned-release", &target, |_| None);
        assert!(!absent.contains_key(VAR), "unset switch must not be injected");

        let present = build_payload_environment_with(&paths, Path::new("/isolated/launcher"),
            Path::new("/isolated/capsule"), "sha256:owned-release", &target,
            |key| (key == VAR).then(|| std::ffi::OsString::from("1")));
        assert_eq!(present.get(VAR).map(String::as_str), Some("1"));
    }

    #[test]
    fn payload_environment_passes_client_update_overrides_only_for_allowlisted_names() {
        const ALLOWED: [(&str, &str); 6] = [
            ("MORPHEUS_CLIENT_UPDATE_AUTHORITY", "Developer ID Application: Example Corp"),
            ("MORPHEUS_CLIENT_UPDATE_ENABLED", "false"),
            ("MORPHEUS_CLIENT_UPDATE_FEED_URL", "https://updates.example/latest-mac.yml"),
            ("MORPHEUS_CLIENT_VERSION", "1.2.3"),
            ("MORPHEUS_UPDATE_FEED_URL", "https://legacy.example/latest-mac.yml"),
            ("MORPHEUS_UPDATE_SIGNING_AUTHORITY", "Developer ID Application: Legacy Corp"),
        ];
        let paths = LauncherPaths::new(PathBuf::from("/isolated/state"));
        let target = CapsuleTarget { os: "macos".into(), arch: "aarch64".into() };

        let environment = build_payload_environment_with(
            &paths,
            Path::new("/isolated/launcher"),
            Path::new("/isolated/capsule"),
            "sha256:owned-release",
            &target,
            |key| {
                ALLOWED
                    .iter()
                    .find(|(name, _)| *name == key)
                    .map(|(_, value)| std::ffi::OsString::from(value))
            },
        );
        for (name, value) in ALLOWED {
            assert_eq!(
                environment.get(name).map(String::as_str),
                Some(value),
                "{name} must be forwarded to the payload"
            );
        }
        assert!(!environment.contains_key("MORPHEUS_CLIENT_UPDATE_AUTHORITY_EXTRA"));
        assert!(!environment.contains_key("MORPHEUS_SECRET_TOKEN"));
    }

    #[test]
    fn payload_environment_drops_unlisted_environment_variables() {
        let paths = LauncherPaths::new(PathBuf::from("/isolated/state"));
        let target = CapsuleTarget { os: "macos".into(), arch: "aarch64".into() };
        let environment = build_payload_environment_with(
            &paths,
            Path::new("/isolated/launcher"),
            Path::new("/isolated/capsule"),
            "sha256:owned-release",
            &target,
            |_| Some(std::ffi::OsString::from("secret")),
        );
        assert_eq!(environment.get("MORPHEUS_CLIENT_UPDATE_AUTHORITY").map(String::as_str), Some("secret"));
        assert!(!environment.contains_key("AWS_SECRET_ACCESS_KEY"));
        assert!(!environment.contains_key("MORPHEUS_CLIENT_UPDATE_AUTHORITY_EXTRA"));
        assert!(!environment.contains_key("RANDOM_UNLISTED"));
    }

    #[test]
    fn clean_restart_and_stale_identity_recover_but_live_prior_payload_blocks_without_signals() {
        let temp = tempfile::tempdir().expect("state");
        let paths = LauncherPaths::new(temp.path().join("state"));
        let marker = temp.path().join("must-not-spawn");
        let script = format!("#!/bin/sh\necho started > '{}'\nexit 0\n", marker.display());
        let (candidate, target) = isolated_capsule(&temp.path().join("candidate"), &script);
        initialize_isolated(&paths, &candidate);
        stop_persisted_direct_child(&paths).expect("clean restart");
        let identity = ProcessIdentity::observe(unsafe { libc::getpid() }).expect("self").expect("identity");
        update_locked(&paths.control, |state| {
            state.direct_child = Some(DirectChild { release_id: candidate.release_id.clone(), identity }); Ok(())
        }).expect("live prior child");
        assert!(stop_persisted_direct_child(&paths).is_err());
        supervise_cycle(&paths, &target, Path::new("/isolated/test-launcher"), &candidate).expect_err("unproven prior cleanup blocks viable candidate");
        assert!(!marker.exists(), "no replacement spawned while cleanup unproven");
        assert_eq!(ProcessIdentity::observe(identity.pid).expect("self not signalled"), Some(identity));
        update_locked(&paths.control, |state| {
            state.direct_child.as_mut().expect("child").identity.start_identity += 1; Ok(())
        }).expect("stale identity");
        stop_persisted_direct_child(&paths).expect("stale policy");
        assert!(ControlState::load(&paths.control).expect("state").expect("control").direct_child.is_none());
        assert_eq!(ProcessIdentity::observe(identity.pid).expect("reused PID not signalled"), Some(identity));
        assert!(wait_without_reaping(identity.pid).is_err(), "non-child WNOWAIT must fail rather than reap");
    }

    #[test]
    fn post_spawn_persistence_failure_uses_the_same_group_gate() {
        let temp = tempfile::tempdir().expect("state");
        let paths = LauncherPaths::new(temp.path().join("state"));
        let (candidate, target) = isolated_capsule(&temp.path().join("candidate"), "#!/bin/sh\n/bin/sleep 30 & wait\n");
        initialize_isolated(&paths, &candidate);
        std::fs::write(&paths.control.control, b"{}").expect("inject invalid persistence");
        let outcome = launch_and_wait(&paths, &candidate.release_id, &candidate, &target, Path::new("/isolated/test-launcher"), XattrPolicy::Strict);
        assert!(matches!(outcome, LaunchAttemptOutcome::FailedBeforeRunning(_)));
        // launch_and_wait cannot return this outcome until the owned group
        // has passed the same no-live/reap/ESRCH gate as registered payloads.
        preserve_test_evidence("post-spawn-persist-error", temp.path());
    }

    fn capsule(release: &str) -> CapsuleRef {
        CapsuleRef {
            release_id: release.to_string(),
            root: PathBuf::from(format!("/{release}")),
            entrypoint: PathBuf::from(format!("/{release}/run")),
            metadata: serde_json::Value::Null,
        }
    }

    fn external_state() -> ControlState {
        let seed = capsule("seed");
        let current = capsule("current");
        let previous = capsule("previous");
        ControlState {
            schema_version: crate::control::CONTROL_SCHEMA_VERSION,
            revision: 1,
            trusted_seed: crate::TrustedSeed {
                capsule: seed,
                trust_anchor: "/outer".into(),
                metadata: serde_json::Value::Null,
            },
            external_current: Some(current.clone()),
            external_previous: Some(previous),
            selected: SelectedRuntime::external(current),
            direct_child: None,
            last_diagnostic: None,
        }
    }

    #[test]
    fn retry_delay_is_bounded() {
        assert_eq!(
            next_retry_delay(Duration::from_millis(100)),
            Duration::from_millis(200)
        );
        assert_eq!(
            next_retry_delay(Duration::from_secs(2)),
            Duration::from_secs(2)
        );
    }

    #[test]
    fn fallback_candidates_are_current_previous_then_seed_without_duplicates() {
        let state = external_state();
        assert_eq!(
            launch_candidates(&state)
                .into_iter()
                .map(|candidate| candidate.release_id)
                .collect::<Vec<_>>(),
            ["current", "previous", "seed"]
        );
    }

    #[test]
    fn only_failures_before_running_allow_candidate_fallback() {
        assert!(
            LaunchAttemptOutcome::FailedBeforeRunning(LauncherError::Launch("failed".into()))
                .allows_candidate_fallback()
        );
        for raw_status in [0, 1 << 8, 75 << 8, libc::SIGTERM] {
            assert!(
                !LaunchAttemptOutcome::RanThenExited(ExitStatus::from_raw(raw_status))
                    .allows_candidate_fallback()
            );
        }
    }

    #[test]
    fn registered_exit_retries_with_backoff_unless_selection_changed() {
        let mut state = external_state();
        let current = capsule("current");
        assert!(!selection_changed_since_candidate(&state, &current));
        apply_selected_candidate(&mut state, &capsule("newer"));
        assert!(selection_changed_since_candidate(&state, &current));
    }

    #[test]
    fn immediate_selection_rotates_once_and_same_release_is_idempotent() {
        let mut state = external_state();
        let candidate = capsule("candidate");
        apply_selected_candidate(&mut state, &candidate);
        assert_eq!(state.external_current, Some(candidate.clone()));
        assert_eq!(
            state
                .external_previous
                .as_ref()
                .map(|value| value.release_id.as_str()),
            Some("current")
        );
        apply_selected_candidate(&mut state, &candidate);
        assert_eq!(state.external_current, Some(candidate));
        assert_eq!(
            state
                .external_previous
                .as_ref()
                .map(|value| value.release_id.as_str()),
            Some("current")
        );
    }

    #[test]
    fn stale_spawn_projection_cannot_replace_a_newer_selection() {
        let mut state = external_state();
        let newer = capsule("newer");
        apply_selected_candidate(&mut state, &newer);
        let before = state.clone();
        assert!(!apply_running_candidate_if_origin(
            &mut state,
            "current",
            &capsule("current"),
            ProcessIdentity {
                pid: 42,
                start_identity: 9,
            },
        ));
        assert_eq!(state, before);
    }

    #[test]
    fn previous_and_seed_projection_keep_fallback_facts_consistent() {
        let mut state = external_state();
        let failed = state.external_current.clone().expect("current");
        let previous = state.external_previous.clone().expect("previous");
        apply_running_candidate(
            &mut state,
            &previous,
            ProcessIdentity {
                pid: 42,
                start_identity: 9,
            },
        );
        assert_eq!(state.external_current, Some(previous));
        assert_eq!(state.external_previous, Some(failed));
        let seed = state.trusted_seed.capsule.clone();
        apply_running_candidate(
            &mut state,
            &seed,
            ProcessIdentity {
                pid: 43,
                start_identity: 10,
            },
        );
        assert!(matches!(state.selected, SelectedRuntime::Seed { .. }));
        assert_eq!(
            state
                .direct_child
                .as_ref()
                .map(|child| child.release_id.as_str()),
            Some("seed")
        );
    }

    #[test]
    fn unregistered_child_is_reaped() {
        let temp = tempfile::tempdir().expect("state");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 30"])
            .process_group(0)
            .spawn()
            .expect("spawn child");
        let identity = ProcessIdentity::observe(child.id() as i32).expect("observe").expect("identity");
        crate::process::record_test_group(identity);
        wait_owned_child(&paths, &capsule("isolated"), identity, &mut child);
        assert!(child.try_wait().expect("observe child").is_some());
    }
}
