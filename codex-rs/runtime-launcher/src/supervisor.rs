use crate::ArmCandidateRequest;
use crate::LauncherError;
use crate::Result;
use crate::SelectCandidateRequest;
use crate::capsule::CapsuleRecord;
use crate::capsule::CapsuleTarget;
use crate::capsule::gc_unreferenced_external_artifacts;
use crate::capsule::import_incoming;
use crate::capsule::load_and_verify_capsule;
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
use crate::process::terminate_identity_and_wait;
use crate::seed::discover_seed;
use serde::Serialize;
use std::collections::BTreeSet;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::ExitStatusExt;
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
    SelectionChanged,
    RanThenExited(ExitStatus),
    RanThenWaitFailed(LauncherError),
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

/// One-release compatibility surface. Selection is already durable; arming is a no-op.
pub fn arm_candidate(
    paths: &LauncherPaths,
    request: ArmCandidateRequest,
) -> Result<SelectCandidateResult> {
    validate_arm_candidate(&request)?;
    let control = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state is not initialized".to_string()))?;
    Ok(SelectCandidateResult {
        activation_id: request.activation_id,
        release_id: control.selected.capsule().release_id.clone(),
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
    best_effort_rebind_seed(paths, seed);
    retry_delay = RETRY_INITIAL_DELAY;
    loop {
        match supervise_cycle(paths, &target, launcher_path) {
            Ok(()) => retry_delay = RETRY_INITIAL_DELAY,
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
) -> Result<()> {
    best_effort_stop_persisted_direct_child(paths);
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    let origin_release_id = state.selected.capsule().release_id.clone();
    let candidates = launch_candidates(&state);
    let mut last_error = None;

    for candidate in candidates {
        let outcome = launch_and_wait(paths, &origin_release_id, &candidate, target, launcher_path);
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
            LaunchAttemptOutcome::SelectionChanged => return Ok(()),
            LaunchAttemptOutcome::RanThenExited(status) => {
                best_effort_clear_direct_child(paths, None);
                let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                    LauncherError::Conflict("control state disappeared".to_string())
                })?;
                if selection_changed_since_candidate(&latest, &candidate) {
                    return Ok(());
                }
                best_effort_diagnostic(
                    paths,
                    &candidate.release_id,
                    exit_diagnostic_code(&status),
                    &format!("long-running payload exited unexpectedly: {status}"),
                );
                return Err(LauncherError::Launch(format!(
                    "payload {} exited unexpectedly: {status}",
                    candidate.release_id
                )));
            }
            LaunchAttemptOutcome::RanThenWaitFailed(error) => {
                best_effort_clear_direct_child(paths, None);
                best_effort_diagnostic(
                    paths,
                    &candidate.release_id,
                    "payload_wait_failed",
                    &error.to_string(),
                );
                return Err(error);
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
) -> LaunchAttemptOutcome {
    let record = match load_and_verify_capsule(&capsule.root, target) {
        Ok(record) => record,
        Err(error) => return LaunchAttemptOutcome::FailedBeforeRunning(error),
    };
    if record.release_id != capsule.release_id {
        return LaunchAttemptOutcome::FailedBeforeRunning(LauncherError::InvalidArtifact(format!(
            "verified release {} does not match selected release {}",
            record.release_id, capsule.release_id
        )));
    }
    let verified = match verify_record_for_spawn(&record, target) {
        Ok(verified) => verified,
        Err(error) => return LaunchAttemptOutcome::FailedBeforeRunning(error),
    };
    let mut command = std::process::Command::new(&verified.executable);
    command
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
    let pid = match i32::try_from(child.id()) {
        Ok(pid) => pid,
        Err(_) => {
            reap_unregistered_child(&mut child);
            return LaunchAttemptOutcome::FailedBeforeRunning(LauncherError::Launch(
                "spawned payload pid does not fit i32".to_string(),
            ));
        }
    };
    let identity = match ProcessIdentity::observe(pid) {
        Ok(Some(identity)) => identity,
        Ok(None) => {
            return match child.wait() {
                Ok(status) => LaunchAttemptOutcome::FailedBeforeRunning(LauncherError::Launch(
                    format!("payload exited before its process identity was observed: {status}"),
                )),
                Err(error) => {
                    reap_unregistered_child(&mut child);
                    LaunchAttemptOutcome::FailedBeforeRunning(crate::io_error(
                        "wait for early payload exit",
                        error,
                    ))
                }
            };
        }
        Err(error) => {
            reap_unregistered_child(&mut child);
            return LaunchAttemptOutcome::FailedBeforeRunning(crate::io_error(
                "observe direct payload identity",
                error,
            ));
        }
    };
    match persist_running_selection_and_child(paths, origin_release_id, capsule, identity) {
        Ok(true) => {}
        Ok(false) => {
            reap_unregistered_child(&mut child);
            return LaunchAttemptOutcome::SelectionChanged;
        }
        Err(error) => {
            reap_unregistered_child(&mut child);
            best_effort_clear_direct_child(paths, Some(identity));
            return LaunchAttemptOutcome::FailedBeforeRunning(error);
        }
    }
    match child.wait() {
        Ok(status) => LaunchAttemptOutcome::RanThenExited(status),
        Err(error) => {
            reap_unregistered_child(&mut child);
            LaunchAttemptOutcome::RanThenWaitFailed(crate::io_error(
                "wait for direct payload",
                error,
            ))
        }
    }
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

fn reap_unregistered_child(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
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

fn best_effort_stop_persisted_direct_child(paths: &LauncherPaths) {
    let child = ControlState::load(&paths.control)
        .ok()
        .flatten()
        .and_then(|state| state.direct_child);
    if let Some(child) = child {
        if let Err(error) =
            terminate_identity_and_wait(child.identity, TerminationPolicy::default())
        {
            best_effort_diagnostic(
                paths,
                &child.release_id,
                "direct_child_cleanup_failed",
                &error.to_string(),
            );
        }
        best_effort_clear_direct_child(paths, Some(child.identity));
    }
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
    ]
    .into_iter()
    .flatten()
    {
        if let Some(digest) = canonical_artifact_digest(&artifacts, capsule) {
            protected.insert(digest);
        }
    }
    let _ = gc_unreferenced_external_artifacts(&paths.root, &protected);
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
    const ALLOWLIST: [&str; 17] = [
        "HOME",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "LOGNAME",
        "MORPHEUS_HOME",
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
        if let Some(value) = std::env::var_os(key) {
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

fn validate_arm_candidate(request: &ArmCandidateRequest) -> Result<()> {
    if request.schema_version != REQUEST_SCHEMA_VERSION || request.activation_id.trim().is_empty() {
        return Err(LauncherError::InvalidRequest(
            "arm-candidate request has invalid schemaVersion or activationId".to_string(),
        ));
    }
    Ok(())
}

fn exit_diagnostic_code(status: &ExitStatus) -> &'static str {
    if status.success() {
        "payload_unexpected_successful_exit"
    } else if status.signal().is_some() {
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
        assert!(!LaunchAttemptOutcome::SelectionChanged.allows_candidate_fallback());
        assert!(
            !LaunchAttemptOutcome::RanThenWaitFailed(LauncherError::Launch("failed".into()))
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
        let mut child = std::process::Command::new("/bin/sh")
            .args(["-c", "sleep 30"])
            .spawn()
            .expect("spawn child");
        reap_unregistered_child(&mut child);
        assert!(child.try_wait().expect("observe child").is_some());
    }
}
