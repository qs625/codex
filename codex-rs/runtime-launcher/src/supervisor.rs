use crate::ArmCandidateRequest;
use crate::CandidateReadyRequest;
use crate::LauncherError;
use crate::Result;
use crate::SelectCandidateRequest;
use crate::capsule::CapsuleEntry;
use crate::capsule::CapsuleRecord;
use crate::capsule::CapsuleTarget;
use crate::capsule::gc_unreferenced_external_artifacts;
use crate::capsule::import_incoming;
use crate::capsule::load_and_verify_capsule;
use crate::capsule::verify_record_for_spawn;
use crate::control::ActiveLaunchPhase;
use crate::control::ActiveLaunchRecord;
use crate::control::CapsuleRef;
use crate::control::CommittedSelectionReceipt;
use crate::control::ControlPaths;
use crate::control::ControlState;
use crate::control::ExecutorEpoch;
use crate::control::FailureProjection;
use crate::control::PayloadRegistration;
use crate::control::PendingSelection;
use crate::control::RuntimeGeneration;
use crate::control::SelectedRuntime;
use crate::control::StateLock;
use crate::control::SupervisionObservation;
use crate::control::SupervisionWarning;
use crate::control::cas_update;
use crate::control::load_unlocked;
use crate::control::update_locked;
use crate::migration::migrate_legacy_state;
use crate::process::CooperativeCleanupEvidence;
use crate::process::ProcessCleanupError;
use crate::process::ProcessGroupRecord;
use crate::process::ProcessIdentity;
use crate::process::ProcessRecord;
use crate::process::TerminationPolicy;
use crate::process::TerminationTarget;
use crate::process::signal_identity_if_exact;
use crate::process::terminate_and_observe_empty_with_reporter;
use crate::process::terminate_identity_tree_and_observe_empty;
use crate::seed::discover_seed;
use serde::Serialize;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::process::CommandExt;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::path::PathBuf;
use std::process::ExitStatus;
use std::process::Stdio;
use std::time::Duration;
use std::time::Instant;

const REQUEST_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Debug)]
pub struct LauncherPaths {
    pub root: PathBuf,
    pub control: ControlPaths,
    pub executor_lock: PathBuf,
    pub attempts: PathBuf,
    pub failure_evidence: PathBuf,
}

impl LauncherPaths {
    pub fn new(root: PathBuf) -> Self {
        Self {
            control: ControlPaths::new(root.clone()),
            executor_lock: root.join("executor.lock"),
            attempts: root.join("attempts"),
            failure_evidence: root.join("failure-evidence.json"),
            root,
        }
    }

    fn ensure(&self) -> Result<()> {
        self.control.ensure()?;
        std::fs::create_dir_all(&self.attempts)
            .map_err(|error| crate::io_error(format!("create {}", self.attempts.display()), error))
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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<FailureProjection>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectCandidateResult {
    pub activation_id: String,
    pub release_id: String,
    pub control: ControlState,
}

struct LaunchOutcome {
    status: ExitStatus,
    payload_pid: Option<i32>,
    handoff_committed: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct RuntimeFailure {
    code: String,
    message: String,
    details: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ManagedExecutable {
    release_id: String,
    executable: PathBuf,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum ManagedProcessClassification {
    Verified(ManagedExecutable),
    Ambiguous,
    Unrelated,
}

enum ExternalFallback {
    Restored,
    SelectionChanged,
}

struct ExecutorLease {
    _file: File,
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
    let candidate = import_incoming(&paths.root, &request.activation_id, &request.target)?;
    let candidate = capsule_ref(&candidate);
    let release_id = candidate.release_id.clone();
    let current = load_unlocked(&paths.control)?.ok_or_else(|| {
        LauncherError::Conflict("control state disappeared during candidate import".to_string())
    })?;
    let pending_is_identical = current.pending_selection.as_ref().is_some_and(|pending| {
        pending.activation_id == request.activation_id && pending.candidate == candidate
    });
    let committed_is_identical = selection_is_already_current(&current, &candidate)
        && current.active_launch.is_none()
        && current.pending_selection.is_none()
        && current.committed_selection.as_ref().is_some_and(|receipt| {
            receipt.activation_id == request.activation_id
                && receipt.candidate == candidate
                && receipt.source_generation.is_none()
        });
    let control = if pending_is_identical || committed_is_identical {
        current
    } else {
        update_locked(&paths.control, |state| {
            if let Some(pending) = &state.pending_selection {
                if pending.activation_id == request.activation_id && pending.candidate == candidate
                {
                    return Ok(());
                }
            }
            let source_generation = state
                .active_launch
                .as_ref()
                .and_then(RuntimeGeneration::from_active_launch);
            if state.active_launch.is_some() && source_generation.is_none() {
                retire_unidentified_active_launch(
                    state,
                    "candidate selection found an active launch without durable payload identity",
                );
            }
            state.pending_selection = Some(PendingSelection {
                activation_id: request.activation_id.clone(),
                candidate: candidate.clone(),
                source_generation,
                handoff_ready: state.active_launch.is_none(),
            });
            Ok(())
        })?
    };
    gc_unreferenced_external_artifacts_locked(paths, &control);
    Ok(SelectCandidateResult {
        activation_id: request.activation_id,
        release_id,
        control,
    })
}

pub fn arm_candidate(
    paths: &LauncherPaths,
    request: ArmCandidateRequest,
) -> Result<SelectCandidateResult> {
    validate_arm_candidate(&request)?;
    let _lock = StateLock::acquire(&paths.control)?;
    let control = update_locked(&paths.control, |state| {
        let pending = state.pending_selection.as_mut().ok_or_else(|| {
            LauncherError::Conflict("no Runtime Capsule selection is pending".to_string())
        })?;
        if pending.activation_id != request.activation_id {
            return Err(LauncherError::Conflict(
                "pending Runtime Capsule activation does not match the handoff request".to_string(),
            ));
        }
        pending.handoff_ready = true;
        Ok(())
    })?;
    let pending = control.pending_selection.as_ref().ok_or_else(|| {
        LauncherError::Conflict("pending Runtime Capsule selection disappeared".to_string())
    })?;
    let activation_id = pending.activation_id.clone();
    let release_id = pending.candidate.release_id.clone();
    Ok(SelectCandidateResult {
        activation_id,
        release_id,
        control,
    })
}

pub fn candidate_ready(
    paths: &LauncherPaths,
    request: CandidateReadyRequest,
) -> Result<SelectCandidateResult> {
    if request.schema_version != 1
        || request.activation_id.trim().is_empty()
        || request.release_id.trim().is_empty()
        || request.launch_instance_id.trim().is_empty()
        || request.spawn_attempt_id.trim().is_empty()
    {
        return Err(LauncherError::InvalidRequest(
            "candidate ready request requires schema version 1 and complete activation/generation identity"
                .to_string(),
        ));
    }
    let _lock = StateLock::acquire(&paths.control)?;
    let control = update_locked(&paths.control, |state| {
        let pending = state.pending_selection.as_ref().ok_or_else(|| {
            LauncherError::Conflict("no Runtime Capsule candidate is pending".to_string())
        })?;
        if pending.activation_id != request.activation_id
            || pending.candidate.release_id != request.release_id
        {
            return Err(LauncherError::Conflict(
                "candidate ready acknowledgement does not match the pending activation".to_string(),
            ));
        }
        let active = state.active_launch.as_ref().ok_or_else(|| {
            LauncherError::Conflict(
                "candidate ready acknowledgement has no active launch".to_string(),
            )
        })?;
        if active.launch_instance_id != request.launch_instance_id
            || active.spawn_attempt_id != request.spawn_attempt_id
            || active.selected.capsule() != &pending.candidate
        {
            return Err(LauncherError::Conflict(
                "candidate ready acknowledgement does not match the active generation".to_string(),
            ));
        }
        let source_generation = pending.source_generation.clone();
        commit_pending_selection(state, source_generation.as_ref())
    })?;
    Ok(SelectCandidateResult {
        activation_id: request.activation_id,
        release_id: request.release_id,
        control,
    })
}

pub fn status(paths: &LauncherPaths) -> Result<Status> {
    let control = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state is not initialized".to_string()))?;
    let failure = if control.last_failure.is_some() {
        control.last_failure.clone()
    } else if control.committed_selection.is_none() {
        crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)?.filter(
            |failure| {
                failure.release_id == control.selected.capsule().release_id
                    || failure.fallback.as_ref() == Some(&control.selected)
            },
        )
    } else {
        None
    };
    Ok(Status { control, failure })
}

pub fn run(
    paths: &LauncherPaths,
    outer_bundle: &Path,
    target: CapsuleTarget,
    launcher_path: &Path,
) -> Result<RunOutcome> {
    paths.ensure()?;
    let _executor = ExecutorLease::acquire(&paths.executor_lock)?;
    let (seed, seed_record) = discover_seed(outer_bundle, &target)?;
    migrate_legacy_state(&paths.control)?;
    ControlState::load_or_initialize(&paths.control, seed.clone())?;
    ExecutorEpoch::acquire_and_bump_epoch(&paths.control, seed.clone())?;
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    let state = reconcile_active_launch(paths, state)?;
    let state = reconcile_legacy_takeover(paths, state, &seed_record, &target)?;
    rebind_seed(paths, state.revision, state.executor_epoch, seed)?;
    gc_unreferenced_external_artifacts_at_safe_boundary(paths);

    loop {
        let state = ControlState::load(&paths.control)?
            .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
        let (selected, provisional_activation) = match load_launch_target(&state, &target) {
            Ok(target) => target,
            Err(error)
                if state.pending_selection.is_none()
                    && matches!(state.selected, SelectedRuntime::External { .. }) =>
            {
                let _ = restore_failed_external(
                    paths,
                    &state,
                    RuntimeFailure::load(error.to_string()),
                    None,
                )?;
                continue;
            }
            Err(error) => return Err(error),
        };
        let outcome = match launch_selected(
            paths,
            &state,
            &selected,
            provisional_activation.is_some(),
            &target,
            launcher_path,
        ) {
            Ok(outcome) => outcome,
            Err(error) => {
                let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                    LauncherError::Conflict("control state disappeared".to_string())
                })?;
                if latest.active_launch.is_none()
                    && latest.selected.capsule().release_id != selected.release_id
                    && latest
                        .pending_selection
                        .as_ref()
                        .is_none_or(|pending| pending.candidate.release_id != selected.release_id)
                {
                    continue;
                }
                if latest.active_launch.is_some() {
                    return Err(error);
                }
                if let Some(activation_id) = &provisional_activation {
                    if latest
                        .pending_selection
                        .as_ref()
                        .is_some_and(|pending| pending.activation_id == *activation_id)
                    {
                        fail_pending_candidate(
                            paths,
                            &latest,
                            RuntimeFailure::spawn_or_load(error.to_string()),
                            None,
                        )?;
                    }
                    continue;
                }
                if matches!(latest.selected, SelectedRuntime::External { .. }) {
                    let _ = restore_failed_external(
                        paths,
                        &latest,
                        RuntimeFailure::spawn_or_load(error.to_string()),
                        None,
                    )?;
                    continue;
                }
                return Err(error);
            }
        };
        if let Some(provisional_activation) = &provisional_activation {
            let latest = ControlState::load(&paths.control)?
                .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
            if latest.pending_selection.as_ref().is_some_and(|pending| {
                pending.activation_id == *provisional_activation
                    && pending.candidate.release_id == selected.release_id
            }) {
                let failure =
                    RuntimeFailure::from_exit_status(&outcome.status).unwrap_or_else(|| {
                        RuntimeFailure::spawn_or_load_with_stage(
                            "candidate exited before renderer readiness".to_string(),
                            "renderer_bootstrap",
                        )
                    });
                fail_pending_candidate(paths, &latest, failure, outcome.payload_pid)?;
                continue;
            }
        }
        if should_restart_after_launch(&outcome) {
            continue;
        }
        let Some(failure) = RuntimeFailure::from_exit_status(&outcome.status) else {
            return Ok(RunOutcome::Exited(outcome.status.code().unwrap_or(0)));
        };
        handle_unexpected_payload_exit(paths, &selected.release_id, outcome.payload_pid, failure)?;
    }
}

/// Exit code emitted by Electron after a successfully selected Runtime Capsule
/// update. It asks the Launcher to return to the supervise loop and spawn the
/// current persisted selection.
const CAPSULE_SWITCH_EXIT_CODE: i32 = 75;

fn is_selected_capsule_switch(status: &std::process::ExitStatus) -> bool {
    status.code() == Some(CAPSULE_SWITCH_EXIT_CODE)
}

fn should_restart_after_launch(outcome: &LaunchOutcome) -> bool {
    outcome.handoff_committed || is_selected_capsule_switch(&outcome.status)
}

fn reconcile_legacy_takeover(
    paths: &LauncherPaths,
    state: ControlState,
    seed: &CapsuleRecord,
    target: &CapsuleTarget,
) -> Result<ControlState> {
    if !state.legacy_takeover_pending {
        return Ok(state);
    }
    let inventory = managed_executable_inventory(paths, seed, target);
    let snapshot = match crate::process::snapshot_processes() {
        Ok(snapshot) => snapshot,
        Err(error) => {
            return persist_legacy_takeover(
                paths,
                Vec::new(),
                vec![SupervisionWarning {
                    code: "legacy_discovery_failed".to_string(),
                    message: format!("bounded legacy process discovery failed: {error}"),
                    identity: None,
                    executable: None,
                    release_id: None,
                    first_observed_at: rfc3339_now(),
                    last_attempted_at: rfc3339_now(),
                    attempt_count: 1,
                }],
            );
        }
    };
    let managed_roots = inventory
        .iter()
        .filter_map(|entry| entry.executable.parent())
        .map(Path::to_path_buf)
        .collect::<Vec<_>>();
    let mut observed_exited = Vec::new();
    let mut warnings = Vec::new();
    for process in snapshot {
        let Some(executable) = process.executable.as_ref() else {
            continue;
        };
        let canonical = std::fs::canonicalize(executable).ok();
        match classify_managed_process(
            executable,
            canonical.as_deref(),
            &inventory,
            &paths.root,
            seed,
            &managed_roots,
        ) {
            ManagedProcessClassification::Verified(managed) => {
            match terminate_identity_tree_and_observe_empty(
                process.identity,
                TerminationPolicy::default(),
            ) {
                Ok(evidence) => observed_exited.extend(evidence.observed_exited),
                Err(error) => warnings.push(SupervisionWarning {
                    code: "legacy_managed_cleanup_failed".to_string(),
                    message: format!(
                        "bounded cleanup of verified managed executable failed: {error}"
                    ),
                    identity: Some(process.identity),
                    executable: canonical.clone(),
                    release_id: Some(managed.release_id.clone()),
                    first_observed_at: rfc3339_now(),
                    last_attempted_at: rfc3339_now(),
                    attempt_count: 1,
                }),
            }
            }
            ManagedProcessClassification::Ambiguous => warnings.push(SupervisionWarning {
                    code: "legacy_process_ownership_ambiguous".to_string(),
                    message: "process executable was near a managed Capsule but did not match a verified manifest-declared executable; it was not signaled".to_string(),
                    identity: Some(process.identity),
                    executable: Some(executable.clone()),
                    release_id: None,
                    first_observed_at: rfc3339_now(),
                    last_attempted_at: rfc3339_now(),
                    attempt_count: 1,
                }),
            ManagedProcessClassification::Unrelated => {}
        }
    }
    persist_legacy_takeover(paths, observed_exited, warnings)
}

fn classify_managed_process(
    executable: &Path,
    canonical: Option<&Path>,
    inventory: &[ManagedExecutable],
    state_root: &Path,
    seed: &CapsuleRecord,
    executable_parents: &[PathBuf],
) -> ManagedProcessClassification {
    if let Some(managed) =
        canonical.and_then(|candidate| inventory.iter().find(|entry| entry.executable == candidate))
    {
        return ManagedProcessClassification::Verified(managed.clone());
    }
    if executable_is_under_managed_root(executable, state_root, seed, executable_parents) {
        ManagedProcessClassification::Ambiguous
    } else {
        ManagedProcessClassification::Unrelated
    }
}

fn managed_executable_inventory(
    paths: &LauncherPaths,
    seed: &CapsuleRecord,
    target: &CapsuleTarget,
) -> Vec<ManagedExecutable> {
    let mut records = vec![seed.clone()];
    let artifacts = paths.root.join("artifacts");
    if let Ok(entries) = std::fs::read_dir(&artifacts) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !entry.file_type().is_ok_and(|kind| kind.is_dir())
                || entry.file_name().to_string_lossy().starts_with('.')
            {
                continue;
            }
            if let Ok(record) = load_and_verify_capsule(&path, target) {
                records.push(record);
            }
        }
    }
    let mut inventory = records
        .into_iter()
        .flat_map(|record| {
            let release_id = record.release_id.clone();
            let root = record.root.clone();
            record
                .manifest
                .entries
                .into_iter()
                .filter_map(move |entry| {
                    let CapsuleEntry::File {
                        path,
                        executable: true,
                        ..
                    } = entry
                    else {
                        return None;
                    };
                    let executable = std::fs::canonicalize(root.join(path)).ok()?;
                    Some(ManagedExecutable {
                        release_id: release_id.clone(),
                        executable,
                    })
                })
        })
        .collect::<Vec<_>>();
    inventory.sort_by(|left, right| left.executable.cmp(&right.executable));
    inventory.dedup();
    inventory
}

fn executable_is_under_managed_root(
    executable: &Path,
    state_root: &Path,
    seed: &CapsuleRecord,
    executable_parents: &[PathBuf],
) -> bool {
    executable.starts_with(state_root.join("artifacts"))
        || executable.starts_with(&seed.root)
        || executable_parents
            .iter()
            .any(|parent| executable.starts_with(parent))
}

fn persist_legacy_takeover(
    paths: &LauncherPaths,
    observed_exited: Vec<ProcessIdentity>,
    warnings: Vec<SupervisionWarning>,
) -> Result<ControlState> {
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            next.legacy_takeover_pending = false;
            let mut combined_warnings = match &next.supervision {
                SupervisionObservation::Degraded { warnings, .. } => warnings.clone(),
                _ => Vec::new(),
            };
            let mut prior_processes = match &next.supervision {
                SupervisionObservation::Degraded {
                    observed_processes, ..
                } => observed_processes.clone(),
                _ => Vec::new(),
            };
            let prior_reason = match &next.supervision {
                SupervisionObservation::Degraded { reason, .. } => Some(reason.clone()),
                _ => None,
            };
            combined_warnings.extend(warnings.clone());
            combined_warnings.sort_by(|left, right| {
                (left.identity, &left.code).cmp(&(right.identity, &right.code))
            });
            combined_warnings
                .dedup_by(|left, right| left.identity == right.identity && left.code == right.code);
            if combined_warnings.is_empty()
                && matches!(
                    &next.supervision,
                    SupervisionObservation::CooperativeObservedEmpty { .. }
                )
                && observed_exited.is_empty()
            {
                return Ok(());
            }
            if combined_warnings.is_empty() {
                next.supervision = SupervisionObservation::LegacyTakeoverComplete {
                    observed_identities: observed_exited.clone(),
                    observed_at: rfc3339_now(),
                };
            } else {
                let identities = combined_warnings
                    .iter()
                    .filter_map(|warning| warning.identity)
                    .collect::<BTreeSet<_>>();
                let observed_processes: Vec<ProcessRecord> = crate::process::snapshot_processes()
                    .map(|snapshot| {
                        snapshot
                            .into_iter()
                            .filter(|process| identities.contains(&process.identity))
                            .collect()
                    })
                    .unwrap_or_default();
                prior_processes.extend(observed_processes);
                prior_processes.sort_by_key(|process| process.identity);
                prior_processes.dedup_by_key(|process| process.identity);
                next.supervision = SupervisionObservation::Degraded {
                    generation: None,
                    reason: prior_reason.map_or_else(
                        || {
                            "legacy Runtime takeover completed with non-gating warnings"
                                .to_string()
                        },
                        |reason| {
                            format!(
                                "{reason}; legacy Runtime takeover completed with non-gating warnings"
                            )
                        },
                    ),
                    observed_processes: prior_processes,
                    warnings: combined_warnings,
                    observed_at: rfc3339_now(),
                };
            }
            Ok(())
        },
    )
}

fn reconcile_active_launch(paths: &LauncherPaths, state: ControlState) -> Result<ControlState> {
    let Some(active) = state.active_launch.as_ref() else {
        return Ok(state);
    };
    let Some(payload) = &active.payload_registration else {
        return complete_generation_degraded(
            paths,
            active,
            "a prior launch was reserved without a durable payload registration".to_string(),
            Vec::new(),
            Vec::new(),
        );
    };
    match cleanup_payload(
        paths,
        &active.launch_instance_id,
        payload,
        active.known_descendants.iter().copied().collect(),
    ) {
        Ok(evidence) => complete_generation_stop(paths, active, evidence.observed_exited),
        Err(error) => {
            let reason = format!("prior Runtime generation cleanup failed: {error}");
            let observed_processes = observed_generation_processes(active);
            let warnings = cleanup_warnings(&reason, &observed_processes, None);
            complete_generation_degraded(paths, active, reason, observed_processes, warnings)
        }
    }
}

fn launch_selected(
    paths: &LauncherPaths,
    state: &ControlState,
    selected: &CapsuleRecord,
    provisional: bool,
    target: &CapsuleTarget,
    launcher_path: &Path,
) -> Result<LaunchOutcome> {
    let verified = verify_record_for_spawn(selected, target)?;
    let (launch_instance_id, spawn_attempt_id) = launch_identity();
    let _reserved = reserve_active_launch(
        paths,
        state,
        selected,
        provisional,
        &launch_instance_id,
        &spawn_attempt_id,
    )?;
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
            &launch_instance_id,
            &spawn_attempt_id,
        ))
        .stdin(Stdio::null())
        .process_group(0);
    if let Some(cwd) = &verified.cwd {
        command.current_dir(cwd);
    }
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            clear_active_launch(paths, &launch_instance_id)?;
            return Err(crate::io_error(
                format!("launch {}", verified.executable.display()),
                error,
            ));
        }
    };
    let pid = i32::try_from(child.id())
        .map_err(|_| LauncherError::Launch("spawned payload pid does not fit i32".to_string()))?;
    let Some(process_group) = ProcessGroupRecord::observe(pid)
        .map_err(|error| crate::io_error("observe spawned payload group", error))?
    else {
        let status = child
            .wait()
            .map_err(|error| crate::io_error("wait for early payload exit", error))?;
        clear_active_launch(paths, &launch_instance_id)?;
        return Ok(LaunchOutcome {
            status,
            payload_pid: Some(pid),
            handoff_committed: false,
        });
    };
    let process_group = match process_group.require_dedicated() {
        Ok(process_group) => process_group,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(LauncherError::Launch(format!(
                "spawned payload did not lead a dedicated group: {error}"
            )));
        }
    };
    let payload = PayloadRegistration {
        release_id: verified.release_id.clone(),
        launch_instance_id: launch_instance_id.clone(),
        spawn_attempt_id: spawn_attempt_id.clone(),
        payload: process_group.leader,
        process_group,
    };
    if let Err(error) = persist_active_launch(
        paths,
        &launch_instance_id,
        &spawn_attempt_id,
        payload.clone(),
    ) {
        let durable_target = record_cleanup_target(paths, &launch_instance_id, payload.clone());
        return match (
            durable_target,
            terminate_direct_child(paths, &launch_instance_id, &mut child, &payload),
        ) {
            (Ok(()), Ok(())) => {
                clear_active_launch(paths, &launch_instance_id)?;
                Err(error)
            }
            (Ok(()), Err(cleanup_error)) => {
                let cleanup_error = handle_direct_cleanup_failure(
                    paths,
                    &selected.release_id,
                    &launch_instance_id,
                    "direct payload cleanup after registration failure",
                    cleanup_error,
                )?;
                Err(cleanup_error)
            }
            (Err(record_error), Ok(())) => {
                clear_active_launch(paths, &launch_instance_id)?;
                Err(LauncherError::Launch(format!(
                    "{error}; could not record cleanup target: {record_error}"
                )))
            }
            (Err(record_error), Err(cleanup_error)) => {
                let cleanup_context = format!(
                    "direct payload cleanup after registration failure ({error}; \
                     could not record cleanup target: {record_error})"
                );
                let cleanup_error = handle_direct_cleanup_failure(
                    paths,
                    &selected.release_id,
                    &launch_instance_id,
                    &cleanup_context,
                    cleanup_error,
                )?;
                Err(cleanup_error)
            }
        };
    }

    let mut observed_descendants = BTreeSet::new();
    loop {
        let snapshot = crate::process::snapshot_processes().map_err(|error| {
            LauncherError::Launch(format!("snapshot payload descendants: {error}"))
        })?;
        observed_descendants.extend(crate::process::descendants_of(payload.payload, &snapshot));
        record_observed_descendants(paths, &launch_instance_id, &observed_descendants)?;
        if let Some(status) = child
            .try_wait()
            .map_err(|error| crate::io_error("observe payload exit", error))?
        {
            let cleanup = match cleanup_payload(
                paths,
                &launch_instance_id,
                &payload,
                observed_descendants,
            ) {
                Ok(cleanup) => cleanup,
                Err(error) => {
                    let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                        LauncherError::Conflict("control state disappeared".to_string())
                    })?;
                    let active = latest.active_launch.as_ref().ok_or_else(|| {
                        LauncherError::Conflict(
                            "active Runtime generation disappeared during cleanup".to_string(),
                        )
                    })?;
                    let message = format!(
                        "payload exited but the observed Runtime generation was not empty: {error}"
                    );
                    let observed_processes = observed_generation_processes(active);
                    let warnings =
                        cleanup_warnings(&message, &observed_processes, Some(&selected.release_id));
                    complete_generation_degraded(
                        paths,
                        active,
                        message.clone(),
                        observed_processes,
                        warnings,
                    )?;
                    write_runtime_diagnostic(
                        paths,
                        &selected.release_id,
                        status.code().unwrap_or(1),
                        &message,
                    )?;
                    return Ok(LaunchOutcome {
                        status,
                        payload_pid: Some(pid),
                        handoff_committed: latest
                            .pending_selection
                            .as_ref()
                            .is_some_and(|pending| pending.handoff_ready),
                    });
                }
            };
            let latest = ControlState::load(&paths.control)?
                .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
            let active = latest.active_launch.as_ref().ok_or_else(|| {
                LauncherError::Conflict(
                    "active Runtime generation disappeared before completion".to_string(),
                )
            })?;
            let handoff_committed = latest.pending_selection.as_ref().is_some_and(|pending| {
                pending.handoff_ready
                    && pending.source_generation.as_ref()
                        == RuntimeGeneration::from_active_launch(active).as_ref()
            });
            complete_generation_stop(paths, active, cleanup.observed_exited)?;
            return Ok(LaunchOutcome {
                status,
                payload_pid: Some(pid),
                handoff_committed,
            });
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn terminate_direct_child(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    child: &mut std::process::Child,
    payload: &PayloadRegistration,
) -> std::result::Result<(), ProcessCleanupError> {
    let mut known_descendants =
        snapshot_and_record_descendants(paths, launch_instance_id, payload)?;
    signal_identity_if_exact(payload.payload, libc::SIGTERM)?;
    let term_deadline = Instant::now() + TerminationPolicy::default().term_timeout;
    while Instant::now() < term_deadline {
        known_descendants.extend(snapshot_and_record_descendants(
            paths,
            launch_instance_id,
            payload,
        )?);
        if child.try_wait().map_err(ProcessCleanupError::Io)?.is_some() {
            cleanup_payload(paths, launch_instance_id, payload, known_descendants)?;
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    child.kill().map_err(ProcessCleanupError::Io)?;
    child.wait().map_err(ProcessCleanupError::Io)?;
    cleanup_payload(paths, launch_instance_id, payload, known_descendants)?;
    Ok(())
}

fn snapshot_and_record_descendants(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    payload: &PayloadRegistration,
) -> std::result::Result<BTreeSet<ProcessIdentity>, ProcessCleanupError> {
    let snapshot = crate::process::snapshot_processes()?;
    let descendants = crate::process::descendants_of(payload.payload, &snapshot);
    record_observed_descendants(paths, launch_instance_id, &descendants)
        .map_err(|error| ProcessCleanupError::Io(std::io::Error::other(error.to_string())))?;
    Ok(descendants)
}

fn cleanup_payload(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    payload: &PayloadRegistration,
    known_descendants: BTreeSet<ProcessIdentity>,
) -> std::result::Result<CooperativeCleanupEvidence, ProcessCleanupError> {
    terminate_and_observe_empty_with_reporter(
        &TerminationTarget {
            root: payload.payload,
            process_group: payload.process_group,
            additional_root: None,
            known_descendants,
        },
        TerminationPolicy::default(),
        |tracked| {
            let descendants = tracked
                .iter()
                .copied()
                .filter(|identity| *identity != payload.payload)
                .collect::<BTreeSet<_>>();
            record_observed_descendants(paths, launch_instance_id, &descendants)
                .map_err(|error| ProcessCleanupError::Io(std::io::Error::other(error.to_string())))
        },
    )
}

fn handle_direct_cleanup_failure(
    paths: &LauncherPaths,
    release_id: &str,
    launch_instance_id: &str,
    context: &str,
    error: ProcessCleanupError,
) -> Result<LauncherError> {
    let message = format!(
        "{context} did not prove the observed Runtime generation empty: {error}; \
         the residual is retained as non-gating degraded supervision evidence"
    );
    write_runtime_diagnostic(paths, release_id, 1, &message)?;
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    let active = state.active_launch.as_ref().ok_or_else(|| {
        LauncherError::Conflict(format!(
            "active launch {launch_instance_id} disappeared before degraded evidence"
        ))
    })?;
    let observed_processes = observed_generation_processes(active);
    let warnings = cleanup_warnings(&message, &observed_processes, Some(release_id));
    complete_generation_degraded(paths, active, message.clone(), observed_processes, warnings)?;
    Ok(LauncherError::Launch(message))
}

fn reserve_active_launch(
    paths: &LauncherPaths,
    state: &ControlState,
    selected: &CapsuleRecord,
    provisional: bool,
    launch_instance_id: &str,
    spawn_attempt_id: &str,
) -> Result<ControlState> {
    cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            if next.active_launch.is_some() {
                return Err(LauncherError::Conflict(
                    "an earlier payload launch is still recorded".to_string(),
                ));
            }
            if next.selected != state.selected {
                return Err(LauncherError::Conflict(
                    "selected runtime changed before payload launch".to_string(),
                ));
            }
            let launch_selection = if provisional {
                let pending = next.pending_selection.as_ref().ok_or_else(|| {
                    LauncherError::Conflict(
                        "provisional candidate disappeared before launch".to_string(),
                    )
                })?;
                if !pending.handoff_ready || pending.candidate.release_id != selected.release_id {
                    return Err(LauncherError::Conflict(
                        "provisional launch does not match the armed candidate".to_string(),
                    ));
                }
                SelectedRuntime::external(pending.candidate.clone())
            } else {
                next.selected.clone()
            };
            next.active_launch = Some(ActiveLaunchRecord {
                selected: launch_selection,
                launch_instance_id: launch_instance_id.to_string(),
                spawn_attempt_id: spawn_attempt_id.to_string(),
                phase: ActiveLaunchPhase::SpawnPlanned,
                payload_registration: None,
                known_descendants: Vec::new(),
            });
            Ok(())
        },
    )
}

fn persist_active_launch(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    spawn_attempt_id: &str,
    payload: PayloadRegistration,
) -> Result<()> {
    let current = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    cas_update(
        &paths.control,
        current.revision,
        current.executor_epoch,
        |next| {
            if next
                .active_launch
                .as_ref()
                .is_none_or(|active| active.launch_instance_id != launch_instance_id)
            {
                return Err(LauncherError::Conflict(
                    "payload launch reservation disappeared".to_string(),
                ));
            }
            let selected = next
                .active_launch
                .as_ref()
                .expect("active launch was checked above")
                .selected
                .clone();
            next.active_launch = Some(ActiveLaunchRecord {
                selected,
                launch_instance_id: launch_instance_id.to_string(),
                spawn_attempt_id: spawn_attempt_id.to_string(),
                phase: ActiveLaunchPhase::Running,
                payload_registration: Some(payload.clone()),
                known_descendants: Vec::new(),
            });
            Ok(())
        },
    )?;
    Ok(())
}

fn record_cleanup_target(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    payload: PayloadRegistration,
) -> Result<()> {
    loop {
        let current = ControlState::load(&paths.control)?
            .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
        let active = current.active_launch.as_ref().ok_or_else(|| {
            LauncherError::Conflict("payload launch reservation disappeared".to_string())
        })?;
        if active.launch_instance_id != launch_instance_id {
            return Err(LauncherError::Conflict(
                "payload launch reservation was replaced".to_string(),
            ));
        }
        if active.payload_registration.as_ref() == Some(&payload) {
            return Ok(());
        }
        match cas_update(
            &paths.control,
            current.revision,
            current.executor_epoch,
            |next| {
                let active = next.active_launch.as_mut().ok_or_else(|| {
                    LauncherError::Conflict("payload launch reservation disappeared".to_string())
                })?;
                if active.launch_instance_id != launch_instance_id {
                    return Err(LauncherError::Conflict(
                        "payload launch reservation was replaced".to_string(),
                    ));
                }
                active.phase = ActiveLaunchPhase::Running;
                active.payload_registration = Some(payload.clone());
                active.known_descendants.clear();
                Ok(())
            },
        ) {
            Ok(_) => return Ok(()),
            Err(LauncherError::Conflict(_)) => continue,
            Err(error) => return Err(error),
        }
    }
}

fn record_observed_descendants(
    paths: &LauncherPaths,
    launch_instance_id: &str,
    observed_descendants: &BTreeSet<ProcessIdentity>,
) -> Result<()> {
    if observed_descendants.is_empty() {
        return Ok(());
    }
    loop {
        let current = ControlState::load(&paths.control)?
            .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
        let active = current.active_launch.as_ref().ok_or_else(|| {
            LauncherError::Conflict("payload launch reservation disappeared".to_string())
        })?;
        if active.launch_instance_id != launch_instance_id {
            return Err(LauncherError::Conflict(
                "payload launch reservation was replaced".to_string(),
            ));
        }
        let persisted = active
            .known_descendants
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        if observed_descendants.is_subset(&persisted) {
            return Ok(());
        }
        match cas_update(
            &paths.control,
            current.revision,
            current.executor_epoch,
            |next| {
                let active = next.active_launch.as_mut().ok_or_else(|| {
                    LauncherError::Conflict("payload launch reservation disappeared".to_string())
                })?;
                if active.launch_instance_id != launch_instance_id {
                    return Err(LauncherError::Conflict(
                        "payload launch reservation was replaced".to_string(),
                    ));
                }
                let mut merged = active
                    .known_descendants
                    .iter()
                    .copied()
                    .collect::<BTreeSet<_>>();
                merged.extend(observed_descendants.iter().copied());
                active.known_descendants = merged.into_iter().collect();
                Ok(())
            },
        ) {
            Ok(_) => return Ok(()),
            Err(LauncherError::Conflict(_)) => continue,
            Err(error) => return Err(error),
        }
    }
}

fn launch_identity() -> (String, String) {
    let launch = format!("{}-{}", std::process::id(), unix_time_ms());
    (launch.clone(), format!("runtime-{launch}"))
}

fn build_payload_environment(
    paths: &LauncherPaths,
    launcher_path: &Path,
    capsule_root: &Path,
    release_id: &str,
    target: &CapsuleTarget,
    launch_instance_id: &str,
    spawn_attempt_id: &str,
) -> BTreeMap<String, String> {
    const ALLOWLIST: [&str; 17] = [
        "HOME",
        "USER",
        "LOGNAME",
        "TMPDIR",
        "PATH",
        "SHELL",
        "LANG",
        "LC_ALL",
        "LC_CTYPE",
        "__CF_USER_TEXT_ENCODING",
        "DISPLAY",
        "WAYLAND_DISPLAY",
        "XDG_RUNTIME_DIR",
        "DBUS_SESSION_BUS_ADDRESS",
        "MORPHEUS_HOME",
        "ROOT_WORKER_WORKSPACE",
        "ROOT_WORKER_SOURCE_WORKSPACE",
    ];
    let inherited = std::env::vars().collect::<BTreeMap<_, _>>();
    let mut environment = ALLOWLIST
        .into_iter()
        .filter_map(|name| {
            inherited
                .get(name)
                .map(|value| (name.to_string(), value.clone()))
        })
        .collect::<BTreeMap<_, _>>();
    for (key, value) in [
        (
            "RUNTIME_CAPSULE_FAILURE_EVIDENCE_PATH",
            paths.failure_evidence.display().to_string(),
        ),
        (
            "RUNTIME_CAPSULE_LAUNCHER_PATH",
            launcher_path.display().to_string(),
        ),
        (
            "RUNTIME_CAPSULE_LAUNCHER_HOME",
            paths.root.display().to_string(),
        ),
        ("RUNTIME_CAPSULE_ROOT", capsule_root.display().to_string()),
        ("RUNTIME_CAPSULE_RELEASE_ID", release_id.to_string()),
        ("RUNTIME_CAPSULE_TARGET_OS", target.os.clone()),
        ("RUNTIME_CAPSULE_TARGET_ARCH", target.arch.clone()),
        (
            "RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID",
            launch_instance_id.to_string(),
        ),
        (
            "RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID",
            spawn_attempt_id.to_string(),
        ),
    ] {
        environment.insert(key.to_string(), value);
    }
    environment
}

fn clear_active_launch(paths: &LauncherPaths, launch_instance_id: &str) -> Result<ControlState> {
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    if state
        .active_launch
        .as_ref()
        .is_none_or(|active| active.launch_instance_id != launch_instance_id)
    {
        return Ok(state);
    }
    cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            if next
                .active_launch
                .as_ref()
                .is_some_and(|active| active.launch_instance_id == launch_instance_id)
            {
                next.active_launch = None;
            }
            Ok(())
        },
    )
}

fn complete_generation_stop(
    paths: &LauncherPaths,
    active: &ActiveLaunchRecord,
    observed_identities: BTreeSet<ProcessIdentity>,
) -> Result<ControlState> {
    let generation = RuntimeGeneration::from_active_launch(active).ok_or_else(|| {
        LauncherError::Conflict(
            "cannot complete Runtime generation without durable payload identity".to_string(),
        )
    })?;
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            if next
                .active_launch
                .as_ref()
                .and_then(RuntimeGeneration::from_active_launch)
                .as_ref()
                != Some(&generation)
            {
                return Err(LauncherError::Conflict(
                    "active Runtime generation changed before observed-empty commit".to_string(),
                ));
            }
            let provisional_candidate = next.pending_selection.as_ref().is_some_and(|pending| {
                active.selected.capsule() == &pending.candidate
                    && pending.source_generation.as_ref() != Some(&generation)
            });
            if let Some(pending) = &next.pending_selection {
                if pending.source_generation.as_ref() != Some(&generation) && !provisional_candidate
                {
                    return Err(LauncherError::Conflict(
                        "pending selection is not bound to the stopped Runtime generation"
                            .to_string(),
                    ));
                }
            }
            next.active_launch = None;
            if !provisional_candidate
                && !matches!(&next.supervision, SupervisionObservation::Degraded { .. })
            {
                next.supervision = SupervisionObservation::CooperativeObservedEmpty {
                    generation: Some(generation.clone()),
                    observed_identities: observed_identities.iter().copied().collect(),
                    observed_at: rfc3339_now(),
                };
            }
            if !provisional_candidate
                && next
                    .pending_selection
                    .as_ref()
                    .is_some_and(|pending| !pending.handoff_ready)
            {
                next.pending_selection = None;
                return Ok(());
            }
            Ok(())
        },
    )
}

fn commit_pending_selection(
    state: &mut ControlState,
    stopped_generation: Option<&RuntimeGeneration>,
) -> Result<()> {
    let Some(pending) = state.pending_selection.clone() else {
        return Ok(());
    };
    if pending.source_generation.as_ref() != stopped_generation {
        return Err(LauncherError::Conflict(
            "pending selection cannot commit before its source generation is observed empty"
                .to_string(),
        ));
    }
    if !pending.handoff_ready {
        return Err(LauncherError::Conflict(
            "pending selection handoff was not armed".to_string(),
        ));
    }
    if !selection_is_already_current(state, &pending.candidate) {
        state.external_previous = state.external_current.clone();
        state.external_current = Some(pending.candidate.clone());
        state.selected = SelectedRuntime::external(pending.candidate.clone());
    }
    state.committed_selection = Some(CommittedSelectionReceipt {
        activation_id: pending.activation_id,
        candidate: pending.candidate,
        source_generation: pending.source_generation,
        committed_at: rfc3339_now(),
        control_revision: state
            .revision
            .checked_add(1)
            .ok_or_else(|| LauncherError::Conflict("control revision exhausted".to_string()))?,
    });
    state.last_failure = None;
    state.pending_selection = None;
    Ok(())
}

fn complete_generation_degraded(
    paths: &LauncherPaths,
    active: &ActiveLaunchRecord,
    reason: String,
    observed_processes: Vec<ProcessRecord>,
    warnings: Vec<SupervisionWarning>,
) -> Result<ControlState> {
    let generation = RuntimeGeneration::from_active_launch(active);
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            if next
                .active_launch
                .as_ref()
                .map(|value| &value.launch_instance_id)
                != Some(&active.launch_instance_id)
            {
                return Err(LauncherError::Conflict(
                    "active Runtime generation changed before degraded evidence commit".to_string(),
                ));
            }
            next.active_launch = None;
            merge_degraded_supervision(
                next,
                generation.clone(),
                &reason,
                &observed_processes,
                &warnings,
            );
            next.pending_selection = None;
            Ok(())
        },
    )
}

fn merge_degraded_supervision(
    state: &mut ControlState,
    generation: Option<RuntimeGeneration>,
    reason: &str,
    observed_processes: &[ProcessRecord],
    warnings: &[SupervisionWarning],
) {
    let (
        had_existing_degraded,
        existing_generation,
        existing_reason,
        mut combined_processes,
        mut combined_warnings,
        observed_at,
    ) = match &state.supervision {
        SupervisionObservation::Degraded {
            generation,
            reason,
            observed_processes,
            warnings,
            observed_at,
        } => (
            true,
            generation.clone(),
            Some(reason.clone()),
            observed_processes.clone(),
            warnings.clone(),
            observed_at.clone(),
        ),
        _ => (false, None, None, Vec::new(), Vec::new(), rfc3339_now()),
    };
    combined_processes.extend_from_slice(observed_processes);
    combined_processes.sort_by_key(|process| process.identity);
    combined_processes.dedup_by_key(|process| process.identity);
    for warning in warnings {
        if let Some(existing) = combined_warnings
            .iter_mut()
            .find(|existing| existing.identity == warning.identity && existing.code == warning.code)
        {
            existing.message = warning.message.clone();
            existing.last_attempted_at = warning.last_attempted_at.clone();
            existing.attempt_count = existing.attempt_count.saturating_add(warning.attempt_count);
            if existing.executable.is_none() {
                existing.executable = warning.executable.clone();
            }
            if existing.release_id.is_none() {
                existing.release_id = warning.release_id.clone();
            }
        } else {
            combined_warnings.push(warning.clone());
        }
    }
    combined_warnings
        .sort_by(|left, right| (left.identity, &left.code).cmp(&(right.identity, &right.code)));
    let combined_reason = merge_degraded_reason(existing_reason.as_deref(), reason);
    let combined_generation = if !had_existing_degraded {
        generation
    } else if existing_generation == generation {
        existing_generation
    } else {
        None
    };
    state.supervision = SupervisionObservation::Degraded {
        generation: combined_generation,
        reason: combined_reason,
        observed_processes: combined_processes,
        warnings: combined_warnings,
        observed_at,
    };
}

fn merge_degraded_reason(existing: Option<&str>, new_reason: &str) -> String {
    let mut reasons = existing
        .into_iter()
        .flat_map(|value| value.split("; "))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    for reason in new_reason.split("; ").filter(|value| !value.is_empty()) {
        if !reasons.iter().any(|existing| existing == reason) {
            reasons.push(reason.to_string());
        }
    }
    reasons.join("; ")
}

fn observed_generation_processes(active: &ActiveLaunchRecord) -> Vec<ProcessRecord> {
    let generation = RuntimeGeneration::from_active_launch(active);
    let tracked = active
        .known_descendants
        .iter()
        .copied()
        .chain(generation.as_ref().map(|generation| generation.payload))
        .collect::<BTreeSet<_>>();
    crate::process::snapshot_processes()
        .map(|snapshot| {
            snapshot
                .into_iter()
                .filter(|record| {
                    tracked.contains(&record.identity)
                        || generation
                            .as_ref()
                            .is_some_and(|generation| record.pgid == generation.process_group.pgid)
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
}

fn cleanup_warnings(
    reason: &str,
    processes: &[ProcessRecord],
    release_id: Option<&str>,
) -> Vec<SupervisionWarning> {
    let observed_at = rfc3339_now();
    if processes.is_empty() {
        return vec![SupervisionWarning {
            code: "cleanup_unproven".to_string(),
            message: reason.to_string(),
            identity: None,
            executable: None,
            release_id: release_id.map(str::to_string),
            first_observed_at: observed_at.clone(),
            last_attempted_at: observed_at,
            attempt_count: 1,
        }];
    }
    processes
        .iter()
        .map(|process| SupervisionWarning {
            code: "cleanup_residual".to_string(),
            message: reason.to_string(),
            identity: Some(process.identity),
            executable: process.executable.clone(),
            release_id: release_id.map(str::to_string),
            first_observed_at: observed_at.clone(),
            last_attempted_at: observed_at.clone(),
            attempt_count: 1,
        })
        .collect()
}

fn retire_unidentified_active_launch(state: &mut ControlState, reason: &str) {
    let launch_instance_id = state
        .active_launch
        .as_ref()
        .map(|active| active.launch_instance_id.clone());
    state.active_launch = None;
    let warning = SupervisionWarning {
        code: "missing_generation_identity".to_string(),
        message: launch_instance_id
            .as_ref()
            .map(|launch| format!("{reason}; launchInstanceId={launch}"))
            .unwrap_or_else(|| reason.to_string()),
        identity: None,
        executable: None,
        release_id: None,
        first_observed_at: rfc3339_now(),
        last_attempted_at: rfc3339_now(),
        attempt_count: 1,
    };
    merge_degraded_supervision(state, None, reason, &[], &[warning]);
}

fn restore_failed_external(
    paths: &LauncherPaths,
    state: &ControlState,
    failure: RuntimeFailure,
    payload_pid: Option<i32>,
) -> Result<ExternalFallback> {
    let failed = match &state.selected {
        SelectedRuntime::External { capsule } => capsule.clone(),
        SelectedRuntime::Seed { .. } => {
            return Err(LauncherError::Conflict(
                "only an external selection can fall back".to_string(),
            ));
        }
    };
    let committed_selection = state
        .committed_selection
        .as_ref()
        .filter(|receipt| receipt.candidate.release_id == failed.release_id)
        .cloned();
    let base_evidence = runtime_failure_projection(
        paths,
        failed.clone(),
        failure,
        payload_pid,
        committed_selection.as_ref(),
    )?;
    let restored = match cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            if next.selected.capsule().release_id != failed.release_id {
                return Err(LauncherError::Conflict(
                    "selected runtime changed before fallback".to_string(),
                ));
            }
            if let Some(previous) = next.external_previous.take() {
                next.external_current = Some(previous.clone());
                next.selected = SelectedRuntime::external(previous);
            } else {
                next.external_current = None;
                next.selected = SelectedRuntime::seed(next.trusted_seed.capsule.clone());
            }
            let mut evidence = base_evidence;
            evidence.fallback_release_id = Some(next.selected.capsule().release_id.clone());
            evidence.fallback = Some(next.selected.clone());
            next.last_failure = Some(evidence);
            Ok(())
        },
    ) {
        Ok(restored) => restored,
        Err(LauncherError::Conflict(_)) => {
            let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                LauncherError::Conflict("control state disappeared during fallback".to_string())
            })?;
            if latest.revision != state.revision || latest.executor_epoch != state.executor_epoch {
                return Ok(ExternalFallback::SelectionChanged);
            }
            return Err(LauncherError::Conflict(
                "external fallback conflicted without a newer selection".to_string(),
            ));
        }
        Err(error) => return Err(error),
    };
    gc_unreferenced_external_artifacts_at_safe_boundary(paths);
    if let Some(evidence) = &restored.last_failure {
        let _ = crate::control::write_json_atomic(&paths.failure_evidence, evidence);
    }
    Ok(ExternalFallback::Restored)
}

fn gc_unreferenced_external_artifacts_at_safe_boundary(paths: &LauncherPaths) {
    let Ok(_lock) = StateLock::acquire(&paths.control) else {
        return;
    };
    let Ok(Some(state)) = load_unlocked(&paths.control) else {
        return;
    };
    gc_unreferenced_external_artifacts_locked(paths, &state);
}

fn gc_unreferenced_external_artifacts_locked(paths: &LauncherPaths, state: &ControlState) {
    let artifacts = paths.root.join("artifacts");
    let mut protected = BTreeSet::new();
    for capsule in [
        state.external_current.as_ref(),
        state.external_previous.as_ref(),
        match &state.selected {
            SelectedRuntime::External { capsule } => Some(capsule),
            SelectedRuntime::Seed { .. } => None,
        },
        state
            .active_launch
            .as_ref()
            .and_then(|active| match &active.selected {
                SelectedRuntime::External { capsule } => Some(capsule),
                SelectedRuntime::Seed { .. } => None,
            }),
        state
            .pending_selection
            .as_ref()
            .map(|pending| &pending.candidate),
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

fn handle_unexpected_payload_exit(
    paths: &LauncherPaths,
    launched_release_id: &str,
    payload_pid: Option<i32>,
    failure: RuntimeFailure,
) -> Result<()> {
    let latest = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    if latest
        .pending_selection
        .as_ref()
        .is_some_and(|pending| pending.candidate.release_id == launched_release_id)
    {
        fail_pending_candidate(paths, &latest, failure, payload_pid)?;
        return Ok(());
    }
    if latest.selected.capsule().release_id != launched_release_id {
        return Ok(());
    }
    if matches!(latest.selected, SelectedRuntime::External { .. }) {
        let _ = restore_failed_external(paths, &latest, failure, payload_pid)?;
    } else {
        write_runtime_failure(paths, &latest, failure, payload_pid)?;
    }
    Ok(())
}

fn fail_pending_candidate(
    paths: &LauncherPaths,
    state: &ControlState,
    failure: RuntimeFailure,
    payload_pid: Option<i32>,
) -> Result<()> {
    let pending = state.pending_selection.as_ref().ok_or_else(|| {
        LauncherError::Conflict(
            "provisional candidate failure has no pending activation".to_string(),
        )
    })?;
    let mut evidence =
        runtime_failure_projection(paths, pending.candidate.clone(), failure, payload_pid, None)?;
    evidence.activation_id.clone_from(&pending.activation_id);
    evidence.source_generation = pending.source_generation.clone();
    evidence.fallback_release_id = Some(state.selected.capsule().release_id.clone());
    evidence.fallback = Some(state.selected.clone());
    let activation_id = pending.activation_id.clone();
    let release_id = pending.candidate.release_id.clone();
    let restored = cas_update(
        &paths.control,
        state.revision,
        state.executor_epoch,
        |next| {
            let current = next.pending_selection.as_ref().ok_or_else(|| {
                LauncherError::Conflict(
                    "provisional candidate changed before failure recovery".to_string(),
                )
            })?;
            if current.activation_id != activation_id || current.candidate.release_id != release_id
            {
                return Err(LauncherError::Conflict(
                    "provisional candidate changed before failure recovery".to_string(),
                ));
            }
            next.pending_selection = None;
            next.last_failure = Some(evidence.clone());
            Ok(())
        },
    )?;
    if let Some(evidence) = &restored.last_failure {
        let _ = crate::control::write_json_atomic(&paths.failure_evidence, evidence);
    }
    gc_unreferenced_external_artifacts_at_safe_boundary(paths);
    Ok(())
}

impl RuntimeFailure {
    fn from_exit_status(status: &ExitStatus) -> Option<Self> {
        if status.success() {
            return None;
        }
        if let Some(signal) = status.signal() {
            return Some(Self {
                code: "payload_exit_signal".to_string(),
                message: format!("payload terminated by signal {signal}"),
                details: BTreeMap::from([("signal".to_string(), signal.to_string())]),
            });
        }
        let code = status.code().unwrap_or(1);
        Some(Self {
            code: "payload_exit_code".to_string(),
            message: format!("payload exited with code {code}"),
            details: BTreeMap::from([("exitCode".to_string(), code.to_string())]),
        })
    }

    fn load(message: String) -> Self {
        Self::spawn_or_load_with_stage(message, "load")
    }

    fn spawn_or_load(message: String) -> Self {
        Self::spawn_or_load_with_stage(message, "spawn_or_load")
    }

    fn spawn_or_load_with_stage(message: String, stage: &str) -> Self {
        Self {
            code: "payload_spawn_or_load_error".to_string(),
            message: format!("payload {stage} failed: {message}"),
            details: BTreeMap::from([("stage".to_string(), stage.to_string())]),
        }
    }
}

fn write_runtime_failure(
    paths: &LauncherPaths,
    expected: &ControlState,
    failure: RuntimeFailure,
    payload_pid: Option<i32>,
) -> Result<()> {
    let failed = expected.selected.capsule().clone();
    let committed_selection = expected
        .committed_selection
        .as_ref()
        .filter(|receipt| receipt.candidate.release_id == failed.release_id);
    let evidence =
        runtime_failure_projection(paths, failed, failure, payload_pid, committed_selection)?;
    let mut expected_revision = expected.revision;
    for _ in 0..3 {
        match cas_update(
            &paths.control,
            expected_revision,
            expected.executor_epoch,
            |next| {
                next.last_failure = Some(evidence.clone());
                Ok(())
            },
        ) {
            Ok(committed) => {
                if let Some(evidence) = &committed.last_failure {
                    let _ = crate::control::write_json_atomic(&paths.failure_evidence, evidence);
                }
                return Ok(());
            }
            Err(LauncherError::Conflict(_)) => {
                let latest = ControlState::load(&paths.control)?.ok_or_else(|| {
                    LauncherError::Conflict(
                        "control state disappeared while recording Runtime failure".to_string(),
                    )
                })?;
                if latest.executor_epoch != expected.executor_epoch
                    || latest.selected != expected.selected
                    || latest.active_launch != expected.active_launch
                    || latest.committed_selection != expected.committed_selection
                {
                    return Ok(());
                }
                expected_revision = latest.revision;
            }
            Err(error) => return Err(error),
        }
    }
    Err(LauncherError::Conflict(
        "control state kept changing while recording Runtime failure".to_string(),
    ))
}

fn runtime_failure_projection(
    paths: &LauncherPaths,
    failed: CapsuleRef,
    failure: RuntimeFailure,
    payload_pid: Option<i32>,
    committed_selection: Option<&CommittedSelectionReceipt>,
) -> Result<FailureProjection> {
    let mut evidence =
        crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
            .ok()
            .flatten()
            .filter(|existing| {
                existing.release_id == failed.release_id
                    && existing.code == "payload_reported_error"
                    && !existing.message.trim().is_empty()
                    && existing.occurred_at.len() <= 64
                    && chrono::DateTime::parse_from_rfc3339(&existing.occurred_at).is_ok()
                    && payload_pid.is_some_and(|pid| {
                        existing
                            .details
                            .get("payloadPid")
                            .is_some_and(|recorded| recorded == &pid.to_string())
                    })
            })
            .unwrap_or_else(|| FailureProjection {
                activation_id: committed_selection.map_or_else(
                    || format!("runtime-{}", unix_time_ms()),
                    |receipt| receipt.activation_id.clone(),
                ),
                release_id: failed.release_id.clone(),
                source_generation: committed_selection
                    .and_then(|receipt| receipt.source_generation.clone()),
                occurred_at: rfc3339_now(),
                fallback_release_id: None,
                code: failure.code,
                message: failure.message,
                failed: Some(failed),
                fallback: None,
                evidence_path: Some(paths.failure_evidence.clone()),
                details: failure.details,
            });
    if let Some(receipt) = committed_selection {
        evidence.activation_id.clone_from(&receipt.activation_id);
        evidence.source_generation = receipt.source_generation.clone();
    }
    evidence.evidence_path = Some(paths.failure_evidence.clone());
    Ok(evidence)
}

fn rebind_seed(
    paths: &LauncherPaths,
    revision: u64,
    epoch: u64,
    seed: crate::TrustedSeed,
) -> Result<ControlState> {
    let state = ControlState::load(&paths.control)?
        .ok_or_else(|| LauncherError::Conflict("control state disappeared".to_string()))?;
    if state.revision != revision || state.executor_epoch != epoch {
        return Err(LauncherError::Conflict(
            "Seed state changed during startup".to_string(),
        ));
    }
    if state.trusted_seed == seed {
        return Ok(state);
    }
    cas_update(&paths.control, revision, epoch, |next| {
        let selected_seed = matches!(next.selected, SelectedRuntime::Seed { .. });
        next.trusted_seed = seed.clone();
        if selected_seed {
            next.selected = SelectedRuntime::seed(seed.capsule.clone());
        }
        Ok(())
    })
}

fn load_selected(state: &ControlState, target: &CapsuleTarget) -> Result<CapsuleRecord> {
    let capsule = state.selected.capsule();
    load_and_verify_capsule(&capsule.root, target)
}

fn load_launch_target(
    state: &ControlState,
    target: &CapsuleTarget,
) -> Result<(CapsuleRecord, Option<String>)> {
    if let Some(pending) = state.pending_selection.as_ref().filter(|pending| {
        pending.handoff_ready
            && pending.source_generation.as_ref().is_none_or(|source| {
                matches!(
                    &state.supervision,
                    SupervisionObservation::CooperativeObservedEmpty {
                        generation: Some(observed),
                        ..
                    } if observed == source
                )
            })
    }) {
        return load_and_verify_capsule(&pending.candidate.root, target)
            .map(|record| (record, Some(pending.activation_id.clone())));
    }
    load_selected(state, target).map(|record| (record, None))
}

fn capsule_ref(record: &CapsuleRecord) -> CapsuleRef {
    CapsuleRef {
        release_id: record.release_id.clone(),
        root: record.root.clone(),
        entrypoint: record.executable.clone(),
        metadata: serde_json::Value::Null,
    }
}

fn selection_is_already_current(state: &ControlState, candidate: &CapsuleRef) -> bool {
    state.external_current.as_ref() == Some(candidate)
        && matches!(
            &state.selected,
            SelectedRuntime::External { capsule } if capsule == candidate
        )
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

fn write_runtime_diagnostic(
    paths: &LauncherPaths,
    release_id: &str,
    code: i32,
    message: &str,
) -> Result<()> {
    crate::control::write_json_atomic(
        &paths.failure_evidence,
        &FailureProjection {
            activation_id: format!("runtime-{}", unix_time_ms()),
            release_id: release_id.to_string(),
            source_generation: None,
            occurred_at: rfc3339_now(),
            fallback_release_id: None,
            code: format!("payload_exit_{code}"),
            message: message.to_string(),
            failed: None,
            fallback: None,
            evidence_path: None,
            details: BTreeMap::new(),
        },
    )
}

fn unix_time_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(u64::MAX)
}

fn rfc3339_now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::CapsuleRef;
    use crate::control::TrustedSeed;
    use sha2::Digest;
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    fn capsule(root: &Path, id: &str) -> CapsuleRef {
        let root = root.join(id);
        CapsuleRef {
            release_id: format!("release-{id}"),
            entrypoint: root.join("bin/runtime"),
            root,
            metadata: serde_json::Value::Null,
        }
    }

    fn capsule_record(root: &Path, id: &str) -> CapsuleRecord {
        let root = root.join(id);
        let executable = root.join("bin/runtime");
        CapsuleRecord {
            release_id: format!("release-{id}"),
            digest: id.to_string(),
            root,
            executable,
            cwd: None,
            manifest: crate::capsule::CapsuleManifest {
                schema_version: 1,
                release_id: format!("release-{id}"),
                target: CapsuleTarget {
                    os: "darwin".to_string(),
                    arch: "arm64".to_string(),
                },
                launch: crate::capsule::CapsuleLaunch {
                    executable: "bin/runtime".to_string(),
                    arguments: Vec::new(),
                    cwd: None,
                },
                process_supervision: crate::capsule::CapsuleProcessSupervision {
                    contract: "cooperative-observed-v1".to_string(),
                    prohibited_behaviors: Vec::new(),
                },
                entries: Vec::new(),
                metadata: serde_json::Value::Null,
            },
        }
    }

    fn write_incoming_capsule(root: &Path, target: &CapsuleTarget, payload: &[u8]) {
        let executable = root.join("bin/runtime");
        std::fs::create_dir_all(executable.parent().expect("bin")).expect("bin");
        std::fs::create_dir_all(root.join("work")).expect("work");
        std::fs::write(&executable, payload).expect("runtime");
        for directory in [root.to_path_buf(), root.join("bin"), root.join("work")] {
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o755))
                .expect("directory mode");
        }
        std::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o755))
            .expect("executable mode");
        let mut manifest = crate::capsule::CapsuleManifest {
            schema_version: 2,
            release_id: format!("sha256:{}", "0".repeat(64)),
            target: target.clone(),
            launch: crate::capsule::CapsuleLaunch {
                executable: "bin/runtime".to_string(),
                arguments: Vec::new(),
                cwd: Some("work".to_string()),
            },
            process_supervision: crate::capsule::CapsuleProcessSupervision {
                contract: "cooperative-observed-v1".to_string(),
                prohibited_behaviors: [
                    "daemonize",
                    "double-fork",
                    "setsid",
                    "process-group-escape",
                ]
                .map(str::to_string)
                .to_vec(),
            },
            entries: vec![
                CapsuleEntry::Directory {
                    path: "bin".to_string(),
                },
                CapsuleEntry::File {
                    path: "bin/runtime".to_string(),
                    sha256: format!("{:x}", sha2::Sha256::digest(payload)),
                    executable: true,
                },
                CapsuleEntry::Directory {
                    path: "work".to_string(),
                },
            ],
            metadata: serde_json::Value::Null,
        };
        manifest.release_id =
            crate::capsule::compute_release_id(&manifest).expect("release identity");
        std::fs::write(
            root.join("capsule.json"),
            serde_json::to_vec_pretty(&manifest).expect("manifest json"),
        )
        .expect("manifest");
        std::fs::set_permissions(
            root.join("capsule.json"),
            std::fs::Permissions::from_mode(0o644),
        )
        .expect("manifest mode");
    }

    #[test]
    fn payload_capsule_entry_accepts_reserved_and_running_launch_tuples() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let target = CapsuleTarget {
            os: "darwin".to_string(),
            arch: "arm64".to_string(),
        };
        let capsule_root = temp.path().join("capsule");
        write_incoming_capsule(&capsule_root, &target, b"runtime");
        let manifest: crate::capsule::CapsuleManifest = serde_json::from_slice(
            &std::fs::read(capsule_root.join("capsule.json")).expect("manifest"),
        )
        .expect("parse manifest");
        let capsule = CapsuleRef {
            release_id: manifest.release_id.clone(),
            root: capsule_root.clone(),
            entrypoint: capsule_root.join("bin/runtime"),
            metadata: serde_json::Value::Null,
        };
        let mut state = ControlState::initialize(TrustedSeed {
            capsule,
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::SpawnPlanned,
            payload_registration: None,
            known_descendants: Vec::new(),
        });
        crate::control::write_json_atomic(&paths.control.control, &state).expect("control");
        let identity = crate::PayloadCapsuleIdentity {
            state_root: paths.root.clone(),
            capsule_root: capsule_root.clone(),
            release_id: manifest.release_id.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
        };

        crate::verify_payload_capsule_entry(&identity, &target, "bin/runtime")
            .expect("reserved tuple");
        let mut mismatched = identity.clone();
        mismatched.spawn_attempt_id = "spawn-other".to_string();
        assert!(matches!(
            crate::verify_payload_capsule_entry(&mismatched, &target, "bin/runtime"),
            Err(LauncherError::Conflict(_))
        ));

        let payload = ProcessIdentity {
            pid: 42,
            start_identity: 7,
        };
        let active = state.active_launch.as_mut().expect("active launch");
        active.phase = ActiveLaunchPhase::Running;
        active.payload_registration = Some(PayloadRegistration {
            release_id: manifest.release_id,
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            payload,
            process_group: ProcessGroupRecord {
                leader: payload,
                pgid: payload.pid,
            },
        });
        crate::control::write_json_atomic(&paths.control.control, &state).expect("control");
        crate::verify_payload_capsule_entry(&identity, &target, "bin/runtime")
            .expect("running tuple");

        let guard = crate::begin_cooperative_capsule_spawn(identity, target, "bin/runtime")
            .expect("cooperative spawn guard");
        let (acquired_tx, acquired_rx) = std::sync::mpsc::channel();
        let control_paths = paths.control.clone();
        let waiter = std::thread::spawn(move || {
            let _lock = crate::control::StateLock::acquire(&control_paths).expect("waiter lock");
            acquired_tx.send(()).expect("send acquired");
        });
        assert!(
            acquired_rx.recv_timeout(Duration::from_millis(50)).is_err(),
            "control mutation must wait while spawn proof is open"
        );
        guard.confirm().expect("confirm cooperative spawn");
        drop(guard);
        acquired_rx
            .recv_timeout(Duration::from_secs(1))
            .expect("control mutation resumes after confirmation");
        waiter.join().expect("waiter");
    }

    #[test]
    fn legacy_process_classification_requires_exact_verified_executable_path() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        let seed = capsule_record(temp.path(), "seed");
        let managed = ManagedExecutable {
            release_id: "release-managed".to_string(),
            executable: paths.root.join("artifacts/a/bin/runtime"),
        };
        let inventory = vec![managed.clone()];

        assert_eq!(
            classify_managed_process(
                &managed.executable,
                Some(&managed.executable),
                &inventory,
                &paths.root,
                &seed,
                &[],
            ),
            ManagedProcessClassification::Verified(managed),
        );
        assert_eq!(
            classify_managed_process(
                &paths.root.join("artifacts/a/bin/unverified-helper"),
                None,
                &inventory,
                &paths.root,
                &seed,
                &[],
            ),
            ManagedProcessClassification::Ambiguous,
        );
        assert_eq!(
            classify_managed_process(
                Path::new("/usr/bin/unrelated"),
                Some(Path::new("/usr/bin/unrelated")),
                &inventory,
                &paths.root,
                &seed,
                &[],
            ),
            ManagedProcessClassification::Unrelated,
        );
    }

    #[test]
    fn candidate_selection_preserves_degraded_ledger_when_retiring_unidentified_launch() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let target = CapsuleTarget {
            os: "darwin".to_string(),
            arch: "arm64".to_string(),
        };
        let historical_identity = ProcessIdentity {
            pid: 42,
            start_identity: 9001,
        };
        let historical_process = ProcessRecord {
            identity: historical_identity,
            parent_pid: 1,
            pgid: 42,
            executable: None,
        };
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "unidentified-launch".to_string(),
            spawn_attempt_id: "unidentified-spawn".to_string(),
            phase: ActiveLaunchPhase::SpawnPlanned,
            payload_registration: None,
            known_descendants: Vec::new(),
        });
        state.supervision = SupervisionObservation::Degraded {
            generation: None,
            reason: "historical residual".to_string(),
            observed_processes: vec![historical_process],
            warnings: vec![SupervisionWarning {
                code: "historical_residual".to_string(),
                message: "historical residual".to_string(),
                identity: Some(historical_identity),
                executable: None,
                release_id: None,
                first_observed_at: "first".to_string(),
                last_attempted_at: "last".to_string(),
                attempt_count: 1,
            }],
            observed_at: "observed".to_string(),
        };
        crate::control::write_json_atomic(&paths.control.control, &state).expect("write control");
        let activation_id = "availability-first";
        write_incoming_capsule(
            &paths.root.join("incoming").join(activation_id),
            &target,
            b"#!/bin/sh\nexit 0\n",
        );

        let selected = select_candidate(
            &paths,
            SelectCandidateRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: activation_id.to_string(),
                target,
                reason: "test".to_string(),
            },
        )
        .expect("select candidate");

        assert!(selected.control.active_launch.is_none());
        assert!(matches!(
            selected.control.pending_selection,
            Some(ref pending)
                if pending.activation_id == activation_id
                    && pending.candidate.release_id == selected.release_id
                    && pending.source_generation.is_none()
                    && pending.handoff_ready
        ));
        assert_ne!(
            selected.control.selected.capsule().release_id,
            selected.release_id
        );
        assert!(matches!(selected.control.committed_selection, None));
        assert!(matches!(
            selected.control.supervision,
            SupervisionObservation::Degraded {
                ref reason,
                ref observed_processes,
                ref warnings,
                ..
            } if reason.contains("historical residual")
                && reason.contains("active launch without durable payload identity")
                && observed_processes
                    .iter()
                    .any(|process| process.identity == historical_identity)
                && warnings
                    .iter()
                    .any(|warning| warning.code == "historical_residual")
                && warnings
                    .iter()
                    .any(|warning| warning.code == "missing_generation_identity")
        ));
    }

    #[test]
    fn same_release_selection_replaces_the_pending_activation_and_retries_idempotently() {
        let temp = tempfile::tempdir().expect("tempdir");
        let temp_root = temp.path().canonicalize().expect("canonical temp root");
        let paths = LauncherPaths::new(temp_root.join("state"));
        paths.ensure().expect("paths");
        let target = CapsuleTarget {
            os: "darwin".to_string(),
            arch: "arm64".to_string(),
        };
        let state = ControlState::initialize(TrustedSeed {
            capsule: capsule(&temp_root, "seed"),
            trust_anchor: temp_root.join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write initial control");
        let payload = b"#!/bin/sh\nexit 0\n";

        for activation_id in ["activation-a", "activation-b"] {
            write_incoming_capsule(
                &paths.root.join("incoming").join(activation_id),
                &target,
                payload,
            );
            select_candidate(
                &paths,
                SelectCandidateRequest {
                    schema_version: REQUEST_SCHEMA_VERSION,
                    activation_id: activation_id.to_string(),
                    target: target.clone(),
                    reason: "test".to_string(),
                },
            )
            .expect("select same release");
        }

        let second = ControlState::load(&paths.control)
            .expect("load second activation")
            .expect("state");
        let second_revision = second.revision;
        assert!(matches!(
            second.pending_selection,
            Some(ref pending)
                if pending.activation_id == "activation-b"
                    && pending.source_generation.is_none()
                    && pending.handoff_ready
        ));
        assert!(second.committed_selection.is_none());

        let retried = select_candidate(
            &paths,
            SelectCandidateRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "activation-b".to_string(),
                target,
                reason: "retry".to_string(),
            },
        )
        .expect("retry same activation");

        assert_eq!(retried.control.revision, second_revision);
        assert_eq!(retried.control.pending_selection, second.pending_selection);
    }

    #[test]
    fn degraded_merge_deduplicates_reason_increments_attempt_and_avoids_cross_generation_claim() {
        let temp = tempfile::tempdir().expect("tempdir");
        let payload = ProcessIdentity {
            pid: 42,
            start_identity: 9001,
        };
        let mut state = active_state(temp.path(), payload);
        let first_generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        let mut second_generation = first_generation.clone();
        second_generation.launch_instance_id = "launch-2".to_string();
        let first_warning = SupervisionWarning {
            code: "cleanup_residual".to_string(),
            message: "cleanup failed".to_string(),
            identity: Some(payload),
            executable: None,
            release_id: None,
            first_observed_at: "first".to_string(),
            last_attempted_at: "attempt-1".to_string(),
            attempt_count: 1,
        };
        state.supervision = SupervisionObservation::Degraded {
            generation: Some(first_generation),
            reason: "historical; cleanup failed".to_string(),
            observed_processes: Vec::new(),
            warnings: vec![first_warning],
            observed_at: "observed-first".to_string(),
        };
        let repeated_warning = SupervisionWarning {
            code: "cleanup_residual".to_string(),
            message: "cleanup failed".to_string(),
            identity: Some(payload),
            executable: None,
            release_id: None,
            first_observed_at: "ignored-new-first".to_string(),
            last_attempted_at: "attempt-2".to_string(),
            attempt_count: 1,
        };

        merge_degraded_supervision(
            &mut state,
            Some(second_generation),
            "cleanup failed",
            &[],
            &[repeated_warning],
        );

        assert!(matches!(
            state.supervision,
            SupervisionObservation::Degraded {
                generation: None,
                ref reason,
                ref warnings,
                ref observed_at,
                ..
            } if reason == "historical; cleanup failed"
                && observed_at == "observed-first"
                && warnings.len() == 1
                && warnings[0].attempt_count == 2
                && warnings[0].first_observed_at == "first"
                && warnings[0].last_attempted_at == "attempt-2"
        ));
    }

    #[test]
    fn degraded_reason_merge_deduplicates_repeated_compound_reason() {
        let reason =
            "cleanup failed; the residual is retained as non-gating degraded supervision evidence";

        assert_eq!(merge_degraded_reason(Some(reason), reason), reason);
    }

    fn active_state(root: &Path, payload: ProcessIdentity) -> ControlState {
        let seed_capsule = capsule(root, "seed");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: seed_capsule.clone(),
            trust_anchor: root.join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::Running,
            payload_registration: Some(PayloadRegistration {
                release_id: seed_capsule.release_id.clone(),
                launch_instance_id: "launch-1".to_string(),
                spawn_attempt_id: "spawn-1".to_string(),
                payload,
                process_group: ProcessGroupRecord {
                    leader: payload,
                    pgid: payload.pid,
                },
            }),
            known_descendants: Vec::new(),
        });
        state
    }

    fn external_state(root: &Path, with_previous: bool) -> ControlState {
        let current = capsule(root, "current");
        let previous = capsule(root, "previous");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(root, "seed"),
            trust_anchor: root.join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.external_current = Some(current.clone());
        state.external_previous = with_previous.then_some(previous);
        state.selected = SelectedRuntime::external(current);
        state
    }

    fn artifact_capsule(state_root: &Path, digit: char) -> CapsuleRef {
        let digest = digit.to_string().repeat(64);
        let root = state_root.join("artifacts").join(&digest);
        std::fs::create_dir_all(&root).expect("artifact");
        CapsuleRef {
            release_id: format!("sha256:{digest}"),
            entrypoint: root.join("bin/runtime"),
            root,
            metadata: serde_json::Value::Null,
        }
    }

    #[test]
    fn activation_gc_keeps_current_and_previous_and_removes_the_retired_generation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let retired = artifact_capsule(&paths.root, 'a');
        let previous = artifact_capsule(&paths.root, 'b');
        let current = artifact_capsule(&paths.root, 'c');
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.external_current = Some(current.clone());
        state.external_previous = Some(previous.clone());
        state.selected = SelectedRuntime::external(current);

        gc_unreferenced_external_artifacts_locked(&paths, &state);

        assert!(!retired.root.exists());
        assert!(previous.root.is_dir());
        assert!(state.selected.capsule().root.is_dir());
    }

    #[test]
    fn fallback_gc_removes_failed_current_after_the_durable_selection_transition() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let previous = artifact_capsule(&paths.root, 'a');
        let failed = artifact_capsule(&paths.root, 'b');
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.external_current = Some(failed.clone());
        state.external_previous = Some(previous.clone());
        state.selected = SelectedRuntime::external(failed);
        crate::control::write_json_atomic(&paths.control.control, &state).expect("write state");

        restore_failed_external(
            &paths,
            &state,
            RuntimeFailure::load("load failed".to_string()),
            None,
        )
        .expect("restore previous");

        let restored = ControlState::load(&paths.control)
            .expect("load state")
            .expect("state");
        assert_eq!(restored.selected.capsule(), &previous);
        assert!(previous.root.is_dir());
        assert!(!state.selected.capsule().root.exists());
    }

    #[test]
    fn seed_fallback_gc_removes_all_unreferenced_external_artifacts() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let failed = artifact_capsule(&paths.root, 'a');
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.external_current = Some(failed.clone());
        state.selected = SelectedRuntime::external(failed.clone());
        crate::control::write_json_atomic(&paths.control.control, &state).expect("write state");

        restore_failed_external(
            &paths,
            &state,
            RuntimeFailure::load("load failed".to_string()),
            None,
        )
        .expect("restore Seed");

        let restored = ControlState::load(&paths.control)
            .expect("load state")
            .expect("state");
        assert!(matches!(restored.selected, SelectedRuntime::Seed { .. }));
        assert!(!failed.root.exists());
    }

    #[test]
    fn active_launch_reference_is_protected_during_gc() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let active = artifact_capsule(&paths.root, 'a');
        let current = artifact_capsule(&paths.root, 'b');
        let retired = artifact_capsule(&paths.root, 'c');
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.external_current = Some(current.clone());
        state.selected = SelectedRuntime::external(current.clone());
        state.active_launch = Some(ActiveLaunchRecord {
            selected: SelectedRuntime::external(active.clone()),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::SpawnPlanned,
            payload_registration: None,
            known_descendants: Vec::new(),
        });

        gc_unreferenced_external_artifacts_locked(&paths, &state);

        assert!(active.root.is_dir());
        assert!(current.root.is_dir());
        assert!(!retired.root.exists());
    }

    #[test]
    fn repeat_selection_of_current_capsule_is_a_control_no_op() {
        let temp = tempfile::tempdir().expect("tempdir");
        let state = external_state(temp.path(), true);
        let current = state
            .external_current
            .as_ref()
            .expect("current external capsule");

        assert!(selection_is_already_current(&state, current));
    }

    #[test]
    fn failed_external_selection_restores_previous_generation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut state = external_state(temp.path(), true);
        let failed = state.selected.capsule().clone();
        let source_payload = ProcessIdentity {
            pid: 41,
            start_identity: 410,
        };
        let source_generation = RuntimeGeneration {
            release_id: "release-source".to_string(),
            launch_instance_id: "launch-source".to_string(),
            payload: source_payload,
            process_group: ProcessGroupRecord {
                leader: source_payload,
                pgid: source_payload.pid,
            },
        };
        state.revision = 1;
        state.committed_selection = Some(CommittedSelectionReceipt {
            activation_id: "activation-failed".to_string(),
            candidate: failed.clone(),
            source_generation: Some(source_generation.clone()),
            committed_at: "2026-10-11T00:00:00.000Z".to_string(),
            control_revision: 1,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");

        match restore_failed_external(
            &paths,
            &state,
            RuntimeFailure::load("load failed".to_string()),
            None,
        )
        .expect("restore previous")
        {
            ExternalFallback::Restored => {}
            ExternalFallback::SelectionChanged => panic!("selection did not change"),
        }
        let restored = ControlState::load(&paths.control)
            .expect("load restored state")
            .expect("restored state");
        assert_eq!(restored.selected.capsule().release_id, "release-previous");
        assert_eq!(
            restored
                .external_current
                .as_ref()
                .map(|capsule| capsule.release_id.as_str()),
            Some("release-previous")
        );
        assert!(restored.external_previous.is_none());

        let evidence =
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read fallback evidence")
                .expect("fallback evidence");
        assert_eq!(evidence.release_id, failed.release_id);
        assert_eq!(evidence.activation_id, "activation-failed");
        assert_eq!(evidence.source_generation, Some(source_generation));
        assert_eq!(
            evidence.fallback_release_id.as_deref(),
            Some("release-previous")
        );
        assert_eq!(restored.last_failure.as_ref(), Some(&evidence));

        std::fs::remove_file(&paths.failure_evidence).expect("remove mirrored failure evidence");
        let recovered_status = status(&paths).expect("status from atomic control evidence");
        assert_eq!(recovered_status.failure, Some(evidence));
    }

    #[test]
    fn failed_only_external_selection_restores_seed() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), false);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");

        match restore_failed_external(
            &paths,
            &state,
            RuntimeFailure::spawn_or_load("spawn failed".to_string()),
            None,
        )
        .expect("restore Seed")
        {
            ExternalFallback::Restored => {}
            ExternalFallback::SelectionChanged => panic!("selection did not change"),
        }
        let restored = ControlState::load(&paths.control)
            .expect("load restored state")
            .expect("restored state");
        assert!(matches!(restored.selected, SelectedRuntime::Seed { .. }));
        assert!(restored.external_current.is_none());
        assert!(restored.external_previous.is_none());
    }

    #[test]
    fn abnormal_external_exit_restores_previous_and_records_exit_code() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), true);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");
        let status = Command::new("/bin/sh")
            .args(["-c", "exit 23"])
            .status()
            .expect("run exited payload");
        let failure = RuntimeFailure::from_exit_status(&status).expect("abnormal payload exit");

        handle_unexpected_payload_exit(&paths, "release-current", None, failure)
            .expect("restore previous");

        let restored = ControlState::load(&paths.control)
            .expect("load restored state")
            .expect("state");
        assert_eq!(restored.selected.capsule().release_id, "release-previous");
        let evidence =
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read evidence")
                .expect("evidence");
        assert_eq!(evidence.code, "payload_exit_code");
        assert_eq!(evidence.details.get("exitCode"), Some(&"23".to_string()));
        assert_eq!(
            evidence.fallback_release_id.as_deref(),
            Some("release-previous")
        );
    }

    #[test]
    fn signaled_external_exit_restores_seed_and_records_signal() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), false);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");
        let status = Command::new("/bin/sh")
            .args(["-c", "kill -TERM $$"])
            .status()
            .expect("run signaled payload");
        let failure = RuntimeFailure::from_exit_status(&status).expect("abnormal payload exit");

        handle_unexpected_payload_exit(&paths, "release-current", None, failure)
            .expect("restore seed");

        let restored = ControlState::load(&paths.control)
            .expect("load restored state")
            .expect("state");
        assert!(matches!(restored.selected, SelectedRuntime::Seed { .. }));
        let evidence =
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read evidence")
                .expect("evidence");
        assert_eq!(evidence.code, "payload_exit_signal");
        assert_eq!(
            evidence.details.get("signal"),
            Some(&libc::SIGTERM.to_string())
        );
    }

    #[test]
    fn successful_exit_and_newer_selection_do_not_trigger_fallback() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), true);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");
        let success = Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .status()
            .expect("run successful payload");
        assert!(RuntimeFailure::from_exit_status(&success).is_none());

        let replacement = capsule(temp.path(), "replacement");
        let mut selected_after_exit = state.clone();
        selected_after_exit.external_previous = selected_after_exit.external_current.clone();
        selected_after_exit.external_current = Some(replacement.clone());
        selected_after_exit.selected = SelectedRuntime::external(replacement);
        crate::control::write_json_atomic(&paths.control.control, &selected_after_exit)
            .expect("write new selection");
        let failed = RuntimeFailure::from_exit_status(
            &Command::new("/bin/sh")
                .args(["-c", "exit 9"])
                .status()
                .expect("run failed payload"),
        )
        .expect("abnormal payload exit");

        handle_unexpected_payload_exit(&paths, "release-current", None, failed)
            .expect("ignore stale payload exit");

        let current = ControlState::load(&paths.control)
            .expect("load current state")
            .expect("state");
        assert_eq!(current.selected.capsule().release_id, "release-replacement");
        assert!(
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read evidence")
                .is_none()
        );
    }

    #[test]
    fn seed_failure_does_not_repopulate_last_failure_after_a_new_selection_commit() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let expected = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        crate::control::write_json_atomic(&paths.control.control, &expected)
            .expect("write seed state");

        let replacement = capsule(temp.path(), "replacement");
        let mut selected_after_failure = expected.clone();
        selected_after_failure.revision = 1;
        selected_after_failure.external_current = Some(replacement.clone());
        selected_after_failure.selected = SelectedRuntime::external(replacement);
        crate::control::write_json_atomic(&paths.control.control, &selected_after_failure)
            .expect("write newer selection");

        write_runtime_failure(
            &paths,
            &expected,
            RuntimeFailure::load("stale Seed failure".to_string()),
            None,
        )
        .expect("ignore stale Seed failure");

        let current = ControlState::load(&paths.control)
            .expect("load current state")
            .expect("state");
        assert_eq!(current.selected, selected_after_failure.selected);
        assert!(current.last_failure.is_none());
        assert!(
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read mirrored failure evidence")
                .is_none()
        );
    }

    #[test]
    fn seed_failure_control_commit_survives_failure_evidence_mirror_io_error() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write seed state");
        std::fs::create_dir(&paths.failure_evidence)
            .expect("make mirror path unwritable as a file");

        write_runtime_failure(
            &paths,
            &state,
            RuntimeFailure::load("Seed failed".to_string()),
            None,
        )
        .expect("control failure commit remains authoritative");

        let committed = ControlState::load(&paths.control)
            .expect("load control")
            .expect("control");
        assert!(committed.last_failure.is_some());
        assert!(paths.failure_evidence.is_dir());
    }

    #[test]
    fn schema_five_fallback_evidence_remains_visible_after_control_migration() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut state = external_state(temp.path(), true);
        let failed = state.selected.capsule().clone();
        let fallback = state.external_previous.take().expect("previous");
        state.external_current = Some(fallback.clone());
        state.selected = SelectedRuntime::external(fallback.clone());
        let mut value = serde_json::to_value(&state).expect("serialize control");
        value["schemaVersion"] = serde_json::Value::from(5);
        crate::control::write_json_atomic(&paths.control.control, &value)
            .expect("write schema five control");
        let evidence = FailureProjection {
            activation_id: "legacy-activation".to_string(),
            release_id: failed.release_id.clone(),
            source_generation: None,
            occurred_at: "2026-10-11T00:00:00.000Z".to_string(),
            fallback_release_id: Some(fallback.release_id.clone()),
            code: "payload_exit_code".to_string(),
            message: "legacy candidate failed".to_string(),
            failed: Some(failed),
            fallback: Some(state.selected.clone()),
            evidence_path: Some(paths.failure_evidence.clone()),
            details: BTreeMap::new(),
        };
        crate::control::write_json_atomic(&paths.failure_evidence, &evidence)
            .expect("write legacy fallback evidence");

        let recovered = status(&paths).expect("status");

        assert_eq!(recovered.failure, Some(evidence));
        assert!(recovered.control.committed_selection.is_none());
        assert!(recovered.control.last_failure.is_none());
    }

    #[test]
    fn capsule_switch_exit_accepts_identical_selection() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), true);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");

        let status = Command::new("/bin/sh")
            .args(["-c", &format!("exit {CAPSULE_SWITCH_EXIT_CODE}")])
            .status()
            .expect("run capsule switch exit");

        assert!(is_selected_capsule_switch(&status));
        assert!(
            RuntimeFailure::from_exit_status(&status).is_some(),
            "exit 75 is still an abnormal payload code outside the supervisor switch path"
        );
    }

    #[test]
    fn capsule_switch_exit_accepts_new_release_selection() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), true);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");

        let replacement = capsule(temp.path(), "replacement");
        let mut selected_after_exit = state.clone();
        selected_after_exit.external_previous = selected_after_exit.external_current.clone();
        selected_after_exit.external_current = Some(replacement.clone());
        selected_after_exit.selected = SelectedRuntime::external(replacement);
        crate::control::write_json_atomic(&paths.control.control, &selected_after_exit)
            .expect("write release selection");

        let status = Command::new("/bin/sh")
            .args(["-c", &format!("exit {CAPSULE_SWITCH_EXIT_CODE}")])
            .status()
            .expect("run capsule switch exit");

        assert!(is_selected_capsule_switch(&status));
    }

    #[test]
    fn committed_handoff_restarts_after_a_non_switch_payload_exit() {
        let status = Command::new("/bin/sh")
            .args(["-c", "exit 9"])
            .status()
            .expect("run abnormal payload exit");
        let outcome = LaunchOutcome {
            status,
            payload_pid: Some(123),
            handoff_committed: true,
        };

        assert!(should_restart_after_launch(&outcome));
    }

    #[test]
    fn old_launcher_preserves_typed_payload_subtype_when_selecting_seed_fallback() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), false);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");
        crate::control::write_json_atomic(
            &paths.failure_evidence,
            &FailureProjection {
                activation_id: "payload-123".to_string(),
                release_id: "release-current".to_string(),
                source_generation: None,
                occurred_at: "2026-09-10T00:00:00.000Z".to_string(),
                fallback_release_id: None,
                code: "payload_reported_error".to_string(),
                message: "renderer initialization failed".to_string(),
                failed: None,
                fallback: None,
                evidence_path: None,
                details: BTreeMap::from([
                    (
                        "failureType".to_string(),
                        "launcher_protocol_incompatible".to_string(),
                    ),
                    ("payloadPid".to_string(), "123".to_string()),
                    ("source".to_string(), "payload".to_string()),
                ]),
            },
        )
        .expect("write payload evidence");

        handle_unexpected_payload_exit(
            &paths,
            "release-current",
            Some(123),
            RuntimeFailure::spawn_or_load("fallback reason".to_string()),
        )
        .expect("restore seed");

        let evidence =
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read evidence")
                .expect("evidence");
        assert_eq!(evidence.code, "payload_reported_error");
        assert_eq!(evidence.message, "renderer initialization failed");
        assert_eq!(
            evidence.details.get("failureType").map(String::as_str),
            Some("launcher_protocol_incompatible")
        );
        assert_eq!(
            evidence.fallback_release_id.as_deref(),
            Some("release-seed")
        );
    }

    #[test]
    fn fallback_drops_a_stale_failure_after_a_new_selection() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = external_state(temp.path(), false);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write external state");

        let replacement = capsule(temp.path(), "replacement");
        let mut selected_after_failure = state.clone();
        selected_after_failure.revision += 1;
        selected_after_failure.external_previous = selected_after_failure.external_current.clone();
        selected_after_failure.external_current = Some(replacement.clone());
        selected_after_failure.selected = SelectedRuntime::external(replacement);
        crate::control::write_json_atomic(&paths.control.control, &selected_after_failure)
            .expect("write newer selection");

        assert!(matches!(
            restore_failed_external(
                &paths,
                &state,
                RuntimeFailure::load("stale load failure".to_string()),
                None,
            )
            .expect("detect newer selection"),
            ExternalFallback::SelectionChanged
        ));
        assert!(
            crate::control::read_json_if_exists::<FailureProjection>(&paths.failure_evidence)
                .expect("read fallback evidence")
                .is_none()
        );
    }

    #[test]
    fn reused_payload_pid_without_residuals_is_observed_empty() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let live = ProcessIdentity::observe(
            i32::try_from(std::process::id()).expect("current pid fits i32"),
        )
        .expect("observe current process")
        .expect("current process is live");
        let stale = ProcessIdentity {
            pid: live.pid,
            start_identity: live.start_identity.wrapping_add(1),
        };
        assert_ne!(stale, live, "test needs a mismatched process identity");
        let state = active_state(temp.path(), stale);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write active state");

        let reconciled = reconcile_active_launch(&paths, state).expect("reconcile stale launch");
        assert!(reconciled.active_launch.is_none());
        assert!(matches!(
            reconciled.supervision,
            SupervisionObservation::CooperativeObservedEmpty { .. }
        ));
    }

    #[test]
    fn missing_payload_without_residuals_is_observed_empty() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut child = std::process::Command::new("sh")
            .args(["-c", "sleep 1"])
            .spawn()
            .expect("spawn short-lived child");
        let child_pid = i32::try_from(child.id()).expect("child pid fits i32");
        let payload = ProcessIdentity::observe(child_pid)
            .expect("observe child process")
            .expect("child process is live");
        child.kill().expect("kill child");
        child.wait().expect("wait for child");
        assert!(
            ProcessIdentity::observe(payload.pid)
                .expect("observe exited child")
                .is_none(),
            "test needs an exited payload root"
        );
        let state = active_state(temp.path(), payload);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write active state");

        let reconciled = reconcile_active_launch(&paths, state).expect("reconcile missing launch");
        assert!(reconciled.active_launch.is_none());
        assert!(
            ControlState::load(&paths.control)
                .expect("load state")
                .expect("state")
                .active_launch
                .is_none()
        );
        assert!(matches!(
            reconciled.supervision,
            SupervisionObservation::CooperativeObservedEmpty { .. }
        ));
    }

    #[test]
    fn direct_cleanup_failures_are_durable_degraded_and_non_gating() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let state = active_state(temp.path(), payload);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write active state");

        let error = handle_direct_cleanup_failure(
            &paths,
            "release-seed",
            "launch-1",
            "test cleanup",
            ProcessCleanupError::Blocked("untracked member".to_string()),
        )
        .expect("classify degraded cleanup");
        assert!(error.to_string().contains("non-gating degraded"));
        let degraded = ControlState::load(&paths.control)
            .expect("load after degraded cleanup")
            .expect("state");
        assert!(degraded.active_launch.is_none());
        assert!(matches!(
            degraded.supervision,
            SupervisionObservation::Degraded { .. }
        ));

        let state = active_state(temp.path(), payload);
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("restore active state");
        let error = handle_direct_cleanup_failure(
            &paths,
            "release-seed",
            "launch-1",
            "test cleanup",
            ProcessCleanupError::TimedOut("still alive".to_string()),
        )
        .expect("classify timeout");
        assert!(error.to_string().contains("timed out"));
        let timed_out = ControlState::load(&paths.control)
            .expect("load after timeout")
            .expect("state");
        assert!(timed_out.active_launch.is_none());
        assert!(
            matches!(
                timed_out.supervision,
                SupervisionObservation::Degraded { .. }
            ),
            "timeout must remain durable non-gating supervision evidence"
        );
    }

    #[test]
    fn persisted_degraded_state_does_not_reject_restart_reconciliation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        state.revision = 17;
        let historical_process = crate::process::ProcessRecord {
            identity: payload,
            parent_pid: 1,
            pgid: payload.pid,
            executable: None,
        };
        state.supervision = SupervisionObservation::Degraded {
            generation: None,
            reason: "manual resolution required".to_string(),
            observed_processes: vec![historical_process.clone()],
            warnings: cleanup_warnings(
                "manual resolution required",
                std::slice::from_ref(&historical_process),
                None,
            ),
            observed_at: rfc3339_now(),
        };
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write degraded state");

        let reconciled =
            reconcile_active_launch(&paths, state).expect("degraded state must not gate restart");

        assert!(reconciled.active_launch.is_none());
        let persisted = ControlState::load(&paths.control)
            .expect("load degraded state")
            .expect("state");
        assert!(matches!(
            persisted.supervision,
            SupervisionObservation::Degraded {
                ref reason,
                ref observed_processes,
                ref warnings,
                ..
            } if reason == "manual resolution required"
                && observed_processes.iter().any(|process| process.identity == payload)
                && warnings.iter().any(|warning| warning.identity == Some(payload))
        ));
    }

    #[test]
    fn migrated_v4_blocked_evidence_survives_successful_active_cleanup() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        let mut value = serde_json::to_value(&state).expect("serialize state");
        value["schemaVersion"] = serde_json::Value::from(4);
        value.as_object_mut().expect("object").remove("supervision");
        value
            .as_object_mut()
            .expect("object")
            .remove("legacyTakeoverPending");
        value["supervisionGate"] = serde_json::json!({
            "kind": "blocked",
            "generation": generation,
            "reason": "historical residual",
            "observedProcesses": [{
                "identity": payload,
                "parentPid": 1,
                "pgid": payload.pid
            }]
        });
        crate::control::write_json_atomic(&paths.control.control, &value)
            .expect("write v4 blocked state");
        let migrated = ControlState::load(&paths.control)
            .expect("load migrated state")
            .expect("state");

        let reconciled =
            reconcile_active_launch(&paths, migrated).expect("cleanup migrated active generation");

        assert!(reconciled.active_launch.is_none());
        assert!(matches!(
            reconciled.supervision,
            SupervisionObservation::Degraded {
                ref reason,
                ref observed_processes,
                ref warnings,
                ..
            } if reason == "historical residual"
                && observed_processes.iter().any(|process| process.identity == payload)
                && warnings.iter().any(|warning| warning.identity == Some(payload))
        ));
    }

    #[test]
    fn schema_three_takeover_without_attributable_processes_does_not_claim_generation_empty() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: capsule(temp.path(), "seed"),
            trust_anchor: temp.path().join("seed-anchor"),
            metadata: serde_json::Value::Null,
        });
        state.legacy_takeover_pending = true;
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write takeover state");

        let completed =
            persist_legacy_takeover(&paths, Vec::new(), Vec::new()).expect("complete takeover");

        assert!(!completed.legacy_takeover_pending);
        assert!(matches!(
            completed.supervision,
            SupervisionObservation::LegacyTakeoverComplete {
                ref observed_identities,
                ..
            } if observed_identities.is_empty()
        ));
    }

    #[test]
    fn degraded_generation_cleanup_discards_an_armed_candidate_without_commit() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        let candidate = capsule(temp.path(), "candidate");
        state.pending_selection = Some(PendingSelection {
            activation_id: "candidate-activation".to_string(),
            candidate: candidate.clone(),
            source_generation: Some(generation.clone()),
            handoff_ready: true,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write pending state");

        let completed = complete_generation_degraded(
            &paths,
            state.active_launch.as_ref().expect("active"),
            "cleanup timed out".to_string(),
            Vec::new(),
            cleanup_warnings("cleanup timed out", &[], None),
        )
        .expect("record degraded cleanup");

        assert!(completed.active_launch.is_none());
        assert!(completed.pending_selection.is_none());
        assert_eq!(completed.selected, state.selected);
        assert!(completed.committed_selection.is_none());
        assert!(matches!(
            completed.supervision,
            SupervisionObservation::Degraded { .. }
        ));
    }

    #[test]
    fn consecutive_degraded_cleanup_merges_warning_evidence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let first = ProcessIdentity {
            pid: 900_001,
            start_identity: 1,
        };
        let second = ProcessIdentity {
            pid: 900_002,
            start_identity: 2,
        };
        let mut state = active_state(temp.path(), first);
        state.supervision = SupervisionObservation::Degraded {
            generation: None,
            reason: "first residual".to_string(),
            observed_processes: vec![crate::process::ProcessRecord {
                identity: first,
                parent_pid: 1,
                pgid: first.pid,
                executable: None,
            }],
            warnings: vec![SupervisionWarning {
                code: "cleanup_residual".to_string(),
                message: "first residual".to_string(),
                identity: Some(first),
                executable: None,
                release_id: None,
                first_observed_at: rfc3339_now(),
                last_attempted_at: rfc3339_now(),
                attempt_count: 1,
            }],
            observed_at: rfc3339_now(),
        };
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write first degraded state");
        let second_process = crate::process::ProcessRecord {
            identity: second,
            parent_pid: 1,
            pgid: second.pid,
            executable: None,
        };

        let completed = complete_generation_degraded(
            &paths,
            state.active_launch.as_ref().expect("active"),
            "second residual".to_string(),
            vec![second_process.clone()],
            cleanup_warnings(
                "second residual",
                std::slice::from_ref(&second_process),
                None,
            ),
        )
        .expect("merge degraded cleanup");

        assert!(matches!(
            completed.supervision,
            SupervisionObservation::Degraded {
                ref observed_processes,
                ref warnings,
                ..
            } if observed_processes.iter().any(|process| process.identity == first)
                && observed_processes.iter().any(|process| process.identity == second)
                && warnings.iter().any(|warning| warning.identity == Some(first))
                && warnings.iter().any(|warning| warning.identity == Some(second))
        ));
    }

    #[test]
    fn degraded_cleanup_discards_an_unarmed_pending_candidate() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        state.pending_selection = Some(PendingSelection {
            activation_id: "candidate-activation".to_string(),
            candidate: capsule(temp.path(), "candidate"),
            source_generation: Some(generation),
            handoff_ready: false,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write unarmed pending state");

        let completed = complete_generation_degraded(
            &paths,
            state.active_launch.as_ref().expect("active"),
            "cleanup timed out".to_string(),
            Vec::new(),
            cleanup_warnings("cleanup timed out", &[], None),
        )
        .expect("complete degraded cleanup");

        assert!(completed.pending_selection.is_none());
        assert_eq!(completed.selected, state.selected);
        assert!(completed.committed_selection.is_none());
    }

    #[test]
    fn degraded_cleanup_discards_an_armed_same_release_restart_without_rotation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let current = capsule(temp.path(), "current");
        let previous = capsule(temp.path(), "previous");
        let mut state = active_state(temp.path(), payload);
        state.external_current = Some(current.clone());
        state.external_previous = Some(previous.clone());
        state.selected = SelectedRuntime::external(current.clone());
        let active = state.active_launch.as_mut().expect("active");
        active.selected = state.selected.clone();
        active
            .payload_registration
            .as_mut()
            .expect("payload")
            .release_id = current.release_id.clone();
        let generation = RuntimeGeneration::from_active_launch(active).expect("generation");
        state.pending_selection = Some(PendingSelection {
            activation_id: "same-release".to_string(),
            candidate: current.clone(),
            source_generation: Some(generation.clone()),
            handoff_ready: true,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write same-release state");

        let completed = complete_generation_degraded(
            &paths,
            state.active_launch.as_ref().expect("active"),
            "cleanup timed out".to_string(),
            Vec::new(),
            cleanup_warnings("cleanup timed out", &[], None),
        )
        .expect("record same-release degraded cleanup");

        assert!(completed.pending_selection.is_none());
        assert_eq!(
            completed.selected,
            SelectedRuntime::external(current.clone())
        );
        assert_eq!(completed.external_current, Some(current));
        assert_eq!(completed.external_previous, Some(previous));
        assert!(completed.committed_selection.is_none());
    }

    #[test]
    fn observed_empty_keeps_candidate_provisional_until_matching_ready() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        let candidate = capsule(temp.path(), "candidate");
        state.pending_selection = Some(PendingSelection {
            activation_id: "candidate-activation".to_string(),
            candidate: candidate.clone(),
            source_generation: Some(generation.clone()),
            handoff_ready: true,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write pending state");

        let completed = complete_generation_stop(
            &paths,
            state.active_launch.as_ref().expect("active"),
            BTreeSet::from([payload]),
        )
        .expect("complete observed empty");

        assert!(completed.active_launch.is_none());
        assert!(completed.pending_selection.is_some());
        assert_eq!(completed.selected, state.selected);
        assert!(completed.external_current.is_none());
        assert!(completed.committed_selection.is_none());
        assert!(matches!(
            completed.supervision,
            SupervisionObservation::CooperativeObservedEmpty {
                generation: Some(ref observed),
                ..
            } if observed == &generation
        ));

        let candidate_payload = ProcessIdentity {
            pid: 999_998,
            start_identity: 2,
        };
        let running = update_locked(&paths.control, |next| {
            next.active_launch = Some(ActiveLaunchRecord {
                selected: SelectedRuntime::external(candidate.clone()),
                launch_instance_id: "candidate-launch".to_string(),
                spawn_attempt_id: "candidate-spawn".to_string(),
                phase: ActiveLaunchPhase::Running,
                payload_registration: Some(PayloadRegistration {
                    release_id: candidate.release_id.clone(),
                    launch_instance_id: "candidate-launch".to_string(),
                    spawn_attempt_id: "candidate-spawn".to_string(),
                    payload: candidate_payload,
                    process_group: ProcessGroupRecord {
                        leader: candidate_payload,
                        pgid: candidate_payload.pid,
                    },
                }),
                known_descendants: Vec::new(),
            });
            Ok(())
        })
        .expect("record provisional candidate");
        for request in [
            CandidateReadyRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "stale-activation".to_string(),
                release_id: candidate.release_id.clone(),
                launch_instance_id: "candidate-launch".to_string(),
                spawn_attempt_id: "candidate-spawn".to_string(),
            },
            CandidateReadyRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "candidate-activation".to_string(),
                release_id: "stale-release".to_string(),
                launch_instance_id: "candidate-launch".to_string(),
                spawn_attempt_id: "candidate-spawn".to_string(),
            },
            CandidateReadyRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "candidate-activation".to_string(),
                release_id: candidate.release_id.clone(),
                launch_instance_id: "stale-launch".to_string(),
                spawn_attempt_id: "candidate-spawn".to_string(),
            },
            CandidateReadyRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "candidate-activation".to_string(),
                release_id: candidate.release_id.clone(),
                launch_instance_id: "candidate-launch".to_string(),
                spawn_attempt_id: "stale-spawn".to_string(),
            },
        ] {
            assert!(candidate_ready(&paths, request).is_err());
            assert_eq!(
                ControlState::load(&paths.control)
                    .expect("load after stale ready")
                    .expect("state"),
                running
            );
        }
        let committed = candidate_ready(
            &paths,
            CandidateReadyRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "candidate-activation".to_string(),
                release_id: candidate.release_id.clone(),
                launch_instance_id: "candidate-launch".to_string(),
                spawn_attempt_id: "candidate-spawn".to_string(),
            },
        )
        .expect("commit matching candidate ready")
        .control;
        assert!(running.pending_selection.is_some());
        assert!(committed.pending_selection.is_none());
        assert_eq!(
            committed.selected,
            SelectedRuntime::external(candidate.clone())
        );
        assert_eq!(committed.external_current, Some(candidate.clone()));
        assert!(matches!(
            committed.committed_selection,
            Some(ref receipt)
                if receipt.activation_id == "candidate-activation"
                    && receipt.source_generation.as_ref() == Some(&generation)
        ));
        let committed_revision = committed.revision;
        assert!(
            candidate_ready(
                &paths,
                CandidateReadyRequest {
                    schema_version: REQUEST_SCHEMA_VERSION,
                    activation_id: "candidate-activation".to_string(),
                    release_id: candidate.release_id,
                    launch_instance_id: "candidate-launch".to_string(),
                    spawn_attempt_id: "candidate-spawn".to_string(),
                },
            )
            .is_err()
        );
        assert_eq!(
            ControlState::load(&paths.control)
                .expect("load after duplicate ready")
                .expect("state")
                .revision,
            committed_revision
        );
    }

    #[test]
    fn observed_empty_keeps_an_armed_same_release_handoff_provisional() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = external_state(temp.path(), true);
        let current = state
            .external_current
            .clone()
            .expect("current external capsule");
        let previous = state.external_previous.clone();
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::Running,
            payload_registration: Some(PayloadRegistration {
                release_id: current.release_id.clone(),
                launch_instance_id: "launch-1".to_string(),
                spawn_attempt_id: "spawn-1".to_string(),
                payload,
                process_group: ProcessGroupRecord {
                    leader: payload,
                    pgid: payload.pid,
                },
            }),
            known_descendants: Vec::new(),
        });
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        state.revision = 1;
        state.committed_selection = Some(CommittedSelectionReceipt {
            activation_id: "older-same-release".to_string(),
            candidate: current.clone(),
            source_generation: Some(generation.clone()),
            committed_at: "2026-10-11T00:00:00.000Z".to_string(),
            control_revision: 1,
        });
        state.pending_selection = Some(PendingSelection {
            activation_id: "same-release-restart".to_string(),
            candidate: current.clone(),
            source_generation: Some(generation.clone()),
            handoff_ready: true,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write same-release handoff");

        let completed = complete_generation_stop(
            &paths,
            state.active_launch.as_ref().expect("active"),
            BTreeSet::from([payload]),
        )
        .expect("complete same-release source");

        assert!(completed.active_launch.is_none());
        assert!(matches!(
            completed.pending_selection,
            Some(ref pending) if pending.activation_id == "same-release-restart"
        ));
        assert_eq!(
            completed.selected,
            SelectedRuntime::external(current.clone())
        );
        assert_eq!(completed.external_current, Some(current));
        assert_eq!(completed.external_previous, previous);
        assert!(matches!(
            completed.committed_selection,
            Some(ref receipt)
                if receipt.activation_id == "older-same-release"
        ));
    }

    #[test]
    fn observed_empty_discards_a_candidate_without_handoff_authorization() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        let original_selection = state.selected.clone();
        state.pending_selection = Some(PendingSelection {
            activation_id: "candidate-activation".to_string(),
            candidate: capsule(temp.path(), "candidate"),
            source_generation: Some(generation),
            handoff_ready: false,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write unarmed pending state");

        let completed = complete_generation_stop(
            &paths,
            state.active_launch.as_ref().expect("active"),
            BTreeSet::from([payload]),
        )
        .expect("complete without handoff");

        assert!(completed.pending_selection.is_none());
        assert_eq!(completed.selected, original_selection);
        assert!(completed.committed_selection.is_none());
    }

    #[test]
    fn arm_candidate_durably_authorizes_only_the_matching_pending_activation() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        let mut state = active_state(temp.path(), payload);
        let generation =
            RuntimeGeneration::from_active_launch(state.active_launch.as_ref().expect("active"))
                .expect("generation");
        state.pending_selection = Some(PendingSelection {
            activation_id: "candidate-activation".to_string(),
            candidate: capsule(temp.path(), "candidate"),
            source_generation: Some(generation),
            handoff_ready: false,
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write pending state");

        let armed = arm_candidate(
            &paths,
            ArmCandidateRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "candidate-activation".to_string(),
            },
        )
        .expect("arm candidate");

        assert!(
            armed
                .control
                .pending_selection
                .as_ref()
                .is_some_and(|pending| pending.handoff_ready)
        );
        assert!(armed.control.committed_selection.is_none());
        let error = arm_candidate(
            &paths,
            ArmCandidateRequest {
                schema_version: REQUEST_SCHEMA_VERSION,
                activation_id: "different-activation".to_string(),
            },
        )
        .expect_err("mismatched activation must be rejected");
        assert!(error.to_string().contains("does not match"));
    }

    #[test]
    fn restart_recovery_reaps_observed_child_after_group_leader_exits() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let child_pid_path = temp.path().join("child.pid");
        let mut command = std::process::Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 & echo $! > \"$1\"; sleep 0.2", "sh"])
            .arg(&child_pid_path);
        unsafe {
            command.pre_exec(|| {
                if libc::setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut leader = command.spawn().expect("spawn generation leader");
        let leader_pid = i32::try_from(leader.id()).expect("leader pid fits i32");
        let process_group = ProcessGroupRecord::observe(leader_pid)
            .expect("observe leader")
            .expect("leader identity")
            .require_dedicated()
            .expect("dedicated process group");
        let deadline = Instant::now() + Duration::from_secs(2);
        let child_pid = loop {
            if let Ok(raw) = std::fs::read_to_string(&child_pid_path) {
                if let Ok(pid) = raw.trim().parse::<i32>() {
                    break pid;
                }
            }
            assert!(Instant::now() < deadline, "child pid was not published");
            std::thread::sleep(Duration::from_millis(10));
        };
        let child_identity = ProcessIdentity::observe(child_pid)
            .expect("observe child")
            .expect("child is alive");
        leader.wait().expect("wait for leader exit");
        assert!(
            child_identity.is_alive().expect("observe reparented child"),
            "fixture child must survive its leader"
        );

        let payload = PayloadRegistration {
            release_id: "release-seed".to_string(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            payload: process_group.leader,
            process_group,
        };
        let mut state = active_state(temp.path(), payload.payload);
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::Running,
            payload_registration: Some(payload),
            known_descendants: vec![child_identity],
        });
        crate::control::write_json_atomic(&paths.control.control, &state)
            .expect("write recoverable generation");

        let reconciled =
            reconcile_active_launch(&paths, state).expect("reconcile reparented child");

        assert!(reconciled.active_launch.is_none());
        assert!(
            !child_identity.is_alive().expect("observe cleaned child"),
            "persisted child identity must be reaped even after leader exit"
        );
        assert!(matches!(
            reconciled.supervision,
            SupervisionObservation::CooperativeObservedEmpty { .. }
        ));
    }

    #[test]
    fn observed_descendants_are_durable_for_restart_recovery() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let payload = ProcessIdentity {
            pid: 999_999,
            start_identity: 1,
        };
        crate::control::write_json_atomic(
            &paths.control.control,
            &active_state(temp.path(), payload),
        )
        .expect("write active state");
        let observed = ProcessIdentity {
            pid: 999_998,
            start_identity: 2,
        };

        record_observed_descendants(&paths, "launch-1", &BTreeSet::from([observed]))
            .expect("record observed descendant");

        let persisted = ControlState::load(&paths.control)
            .expect("load persisted state")
            .expect("state")
            .active_launch
            .expect("active launch")
            .known_descendants;
        assert_eq!(persisted, vec![observed]);
    }

    #[test]
    fn direct_cleanup_persists_its_final_descendant_snapshot() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = LauncherPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut command = std::process::Command::new("/bin/sh");
        command.arg("-c").arg("sleep 5 & wait");
        unsafe {
            command.pre_exec(|| {
                if libc::setpgid(0, 0) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = command.spawn().expect("spawn direct payload");
        let pid = i32::try_from(child.id()).expect("payload pid fits i32");
        let process_group = ProcessGroupRecord::observe(pid)
            .expect("observe payload group")
            .expect("payload group")
            .require_dedicated()
            .expect("dedicated group");
        let payload = PayloadRegistration {
            release_id: "release-seed".to_string(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            payload: process_group.leader,
            process_group,
        };
        crate::control::write_json_atomic(
            &paths.control.control,
            &active_state(temp.path(), payload.payload),
        )
        .expect("write active state");

        let deadline = Instant::now() + Duration::from_secs(1);
        let observed = loop {
            let snapshot = crate::process::snapshot_processes().expect("snapshot");
            let descendants = crate::process::descendants_of(payload.payload, &snapshot);
            if let Some(identity) = descendants.iter().next().copied() {
                break identity;
            }
            assert!(
                Instant::now() < deadline,
                "shell payload did not create its worker in time"
            );
            std::thread::sleep(Duration::from_millis(10));
        };

        terminate_direct_child(&paths, "launch-1", &mut child, &payload)
            .expect("terminate direct payload");

        let persisted = ControlState::load(&paths.control)
            .expect("load persisted state")
            .expect("state")
            .active_launch
            .expect("active launch")
            .known_descendants;
        assert_eq!(persisted, vec![observed]);
    }

    #[test]
    fn payload_environment_proves_the_launcher_spawn_generation_without_activation_broker() {
        let paths = LauncherPaths::new(PathBuf::from("/tmp/runtime-launcher-state"));
        let environment = build_payload_environment(
            &paths,
            Path::new("/Applications/Runtime.app/Contents/MacOS/MorpheusLauncher"),
            Path::new("/tmp/runtime-launcher-state/artifacts/release-1"),
            "release-1",
            &CapsuleTarget {
                os: "darwin".to_string(),
                arch: "arm64".to_string(),
            },
            "launch-1",
            "spawn-1",
        );
        assert_eq!(
            environment.get("RUNTIME_CAPSULE_ROOT").map(String::as_str),
            Some("/tmp/runtime-launcher-state/artifacts/release-1")
        );
        assert_eq!(
            environment
                .get("RUNTIME_CAPSULE_RELEASE_ID")
                .map(String::as_str),
            Some("release-1")
        );
        assert_eq!(
            environment
                .get("RUNTIME_CAPSULE_TARGET_OS")
                .map(String::as_str),
            Some("darwin")
        );
        assert_eq!(
            environment
                .get("RUNTIME_CAPSULE_TARGET_ARCH")
                .map(String::as_str),
            Some("arm64")
        );
        assert_eq!(
            environment
                .get("RUNTIME_CAPSULE_LAUNCH_INSTANCE_ID")
                .map(String::as_str),
            Some("launch-1")
        );
        assert_eq!(
            environment
                .get("RUNTIME_CAPSULE_SPAWN_ATTEMPT_ID")
                .map(String::as_str),
            Some("spawn-1")
        );
        assert!(!environment.contains_key("RUNTIME_CAPSULE_ACTIVATION_SOCKET_PATH"));
        assert!(!environment.contains_key("RUNTIME_CAPSULE_ACTIVATION_TOKEN"));
    }
}
