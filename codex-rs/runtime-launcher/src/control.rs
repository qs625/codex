use crate::LauncherError;
use crate::Result;
use crate::io_error;
use crate::json_error;
use crate::process::ProcessGroupRecord;
use crate::process::ProcessIdentity;
use crate::process::ProcessRecord;
use chrono::DateTime;
use chrono::Utc;
use serde::Deserialize;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub const CONTROL_SCHEMA_VERSION: u32 = 7;

#[derive(Clone, Debug)]
pub struct ControlPaths {
    pub root: PathBuf,
    pub control: PathBuf,
    pub state_lock: PathBuf,
    pub legacy: PathBuf,
}

impl ControlPaths {
    pub fn new(root: PathBuf) -> Self {
        Self {
            control: root.join("control.json"),
            state_lock: root.join("state.lock"),
            legacy: root.join("legacy"),
            root,
        }
    }

    pub fn ensure(&self) -> Result<()> {
        std::fs::create_dir_all(&self.root)
            .map_err(|error| io_error(format!("create {}", self.root.display()), error))
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CapsuleRef {
    pub release_id: String,
    pub root: PathBuf,
    pub entrypoint: PathBuf,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TrustedSeed {
    pub capsule: CapsuleRef,
    pub trust_anchor: PathBuf,
    #[serde(default)]
    pub metadata: serde_json::Value,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", deny_unknown_fields)]
pub enum SelectedRuntime {
    Seed { capsule: CapsuleRef },
    External { capsule: CapsuleRef },
}

impl SelectedRuntime {
    pub fn seed(capsule: CapsuleRef) -> Self {
        Self::Seed { capsule }
    }

    pub fn external(capsule: CapsuleRef) -> Self {
        Self::External { capsule }
    }

    pub fn capsule(&self) -> &CapsuleRef {
        match self {
            Self::Seed { capsule } | Self::External { capsule } => capsule,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ActiveLaunchPhase {
    SpawnPlanned,
    Running,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PayloadRegistration {
    pub release_id: String,
    pub launch_instance_id: String,
    pub spawn_attempt_id: String,
    pub payload: ProcessIdentity,
    pub process_group: ProcessGroupRecord,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ActiveLaunchRecord {
    pub selected: SelectedRuntime,
    pub launch_instance_id: String,
    pub spawn_attempt_id: String,
    pub phase: ActiveLaunchPhase,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload_registration: Option<PayloadRegistration>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuntimeGeneration {
    pub release_id: String,
    pub launch_instance_id: String,
    pub payload: ProcessIdentity,
    pub process_group: ProcessGroupRecord,
}

impl RuntimeGeneration {
    pub fn from_active_launch(active: &ActiveLaunchRecord) -> Option<Self> {
        let payload = active.payload_registration.as_ref()?;
        Some(Self {
            release_id: payload.release_id.clone(),
            launch_instance_id: active.launch_instance_id.clone(),
            payload: payload.payload,
            process_group: payload.process_group,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PendingSelection {
    pub activation_id: String,
    pub candidate: CapsuleRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_generation: Option<RuntimeGeneration>,
    #[serde(default)]
    pub handoff_ready: bool,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommittedSelectionReceipt {
    pub activation_id: String,
    pub candidate: CapsuleRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_generation: Option<RuntimeGeneration>,
    pub committed_at: String,
    pub control_revision: u64,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SupervisionWarning {
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identity: Option<ProcessIdentity>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub executable: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release_id: Option<String>,
    pub first_observed_at: String,
    pub last_attempted_at: String,
    #[serde(default)]
    pub attempt_count: u32,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    tag = "kind",
    deny_unknown_fields
)]
pub enum SupervisionObservation {
    Unobserved {
        reason: String,
        observed_at: String,
    },
    LegacyTakeoverComplete {
        #[serde(
            default,
            rename = "observedIdentities",
            skip_serializing_if = "Vec::is_empty"
        )]
        observed_identities: Vec<ProcessIdentity>,
        observed_at: String,
    },
    DirectPayloadObservedExited {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generation: Option<RuntimeGeneration>,
        #[serde(
            default,
            rename = "observedIdentities",
            skip_serializing_if = "Vec::is_empty"
        )]
        observed_identities: Vec<ProcessIdentity>,
        observed_at: String,
    },
    Degraded {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        generation: Option<RuntimeGeneration>,
        reason: String,
        #[serde(
            default,
            rename = "observedProcesses",
            skip_serializing_if = "Vec::is_empty"
        )]
        observed_processes: Vec<ProcessRecord>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<SupervisionWarning>,
        observed_at: String,
    },
}

impl Default for SupervisionObservation {
    fn default() -> Self {
        Self::Unobserved {
            reason: "no Runtime generation has been supervised yet".to_string(),
            observed_at: timestamp_now(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FailureProjection {
    pub activation_id: String,
    pub release_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_generation: Option<RuntimeGeneration>,
    pub occurred_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_release_id: Option<String>,
    pub code: String,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<CapsuleRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<SelectedRuntime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub evidence_path: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub details: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlState {
    pub schema_version: u32,
    pub revision: u64,
    pub executor_epoch: u64,
    pub trusted_seed: TrustedSeed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_current: Option<CapsuleRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_previous: Option<CapsuleRef>,
    pub selected: SelectedRuntime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_launch: Option<ActiveLaunchRecord>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending_selection: Option<PendingSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub committed_selection: Option<CommittedSelectionReceipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_failure: Option<FailureProjection>,
    #[serde(default)]
    pub supervision: SupervisionObservation,
    #[serde(default)]
    pub legacy_takeover_pending: bool,
}

impl ControlState {
    pub fn initialize(trusted_seed: TrustedSeed) -> Self {
        Self {
            schema_version: CONTROL_SCHEMA_VERSION,
            revision: 0,
            executor_epoch: 0,
            selected: SelectedRuntime::seed(trusted_seed.capsule.clone()),
            trusted_seed,
            external_current: None,
            external_previous: None,
            active_launch: None,
            pending_selection: None,
            committed_selection: None,
            last_failure: None,
            supervision: SupervisionObservation::default(),
            legacy_takeover_pending: false,
        }
    }

    pub fn load(paths: &ControlPaths) -> Result<Option<Self>> {
        load_unlocked(paths)
    }

    pub fn load_or_initialize(paths: &ControlPaths, trusted_seed: TrustedSeed) -> Result<Self> {
        let _lock = StateLock::acquire(paths)?;
        if let Some(state) = load_unlocked(paths)? {
            return Ok(state);
        }
        let state = Self::initialize(trusted_seed);
        state.validate()?;
        write_json_atomic(&paths.control, &state)?;
        Ok(state)
    }

    pub fn validate(&self) -> Result<()> {
        if self.schema_version != CONTROL_SCHEMA_VERSION {
            return Err(LauncherError::Conflict(format!(
                "unsupported control schema {}",
                self.schema_version
            )));
        }
        validate_capsule("trusted Seed", &self.trusted_seed.capsule)?;
        if !self.trusted_seed.trust_anchor.is_absolute() {
            return Err(LauncherError::Conflict(
                "trusted Seed trust anchor must be absolute".to_string(),
            ));
        }
        if let Some(current) = &self.external_current {
            validate_capsule("external current", current)?;
        }
        if let Some(previous) = &self.external_previous {
            validate_capsule("external previous", previous)?;
        }
        if self.external_current.is_none() && self.external_previous.is_some() {
            return Err(LauncherError::Conflict(
                "external previous requires an external current capsule".to_string(),
            ));
        }
        if self
            .external_current
            .as_ref()
            .map(|capsule| &capsule.release_id)
            == self
                .external_previous
                .as_ref()
                .map(|capsule| &capsule.release_id)
            && self.external_current.is_some()
        {
            return Err(LauncherError::Conflict(
                "external current and previous capsules must differ".to_string(),
            ));
        }
        match &self.selected {
            SelectedRuntime::Seed { capsule } if capsule != &self.trusted_seed.capsule => {
                return Err(LauncherError::Conflict(
                    "selected Seed does not match trusted Seed".to_string(),
                ));
            }
            SelectedRuntime::External { capsule }
                if self.external_current.as_ref() != Some(capsule) =>
            {
                return Err(LauncherError::Conflict(
                    "selected external runtime does not match external current".to_string(),
                ));
            }
            _ => {}
        }
        if let Some(active) = &self.active_launch {
            validate_active_launch(active)?;
        }
        if let Some(pending) = &self.pending_selection {
            if pending.activation_id.trim().is_empty() {
                return Err(LauncherError::Conflict(
                    "pending selection requires an activation id".to_string(),
                ));
            }
            validate_capsule("pending selection", &pending.candidate)?;
            if let Some(source) = &pending.source_generation {
                validate_runtime_generation("pending selection source generation", source)?;
            }
            match (&pending.source_generation, &self.active_launch) {
                (Some(source), Some(active))
                    if RuntimeGeneration::from_active_launch(active).as_ref() == Some(source) => {}
                (Some(_), _) => {
                    return Err(LauncherError::Conflict(
                        "pending selection source generation does not match the active launch"
                            .to_string(),
                    ));
                }
                (None, None) => {}
                (None, Some(_)) => {
                    return Err(LauncherError::Conflict(
                        "a pending selection with an active launch requires source generation identity"
                            .to_string(),
                    ));
                }
            }
        }
        if let Some(receipt) = &self.committed_selection {
            if receipt.activation_id.trim().is_empty()
                || !is_valid_rfc3339_timestamp(&receipt.committed_at)
                || receipt.control_revision == 0
                || receipt.control_revision > self.revision
            {
                return Err(LauncherError::Conflict(
                    "committed selection receipt has invalid activation, timestamp, or revision"
                        .to_string(),
                ));
            }
            validate_capsule("committed selection", &receipt.candidate)?;
            if let Some(source) = &receipt.source_generation {
                validate_runtime_generation("committed selection source generation", source)?;
            }
        }
        if let Some(failure) = &self.last_failure {
            validate_failure_projection(failure)?;
        }
        match &self.supervision {
            SupervisionObservation::Unobserved {
                reason,
                observed_at,
            } => {
                if reason.trim().is_empty() || observed_at.trim().is_empty() {
                    return Err(LauncherError::Conflict(
                        "unobserved supervision requires a reason and timestamp".to_string(),
                    ));
                }
            }
            SupervisionObservation::DirectPayloadObservedExited {
                generation,
                observed_identities,
                observed_at,
            } => {
                let Some(generation) = generation else {
                    return Err(LauncherError::Conflict(
                        "direct-payload-exited supervision requires a generation".to_string(),
                    ));
                };
                validate_runtime_generation(
                    "direct-payload-exited supervision generation",
                    generation,
                )?;
                if observed_identities.len() != 1
                    || observed_identities.first() != Some(&generation.payload)
                    || !is_valid_rfc3339_timestamp(observed_at)
                {
                    return Err(LauncherError::Conflict(
                        "direct-payload-exited supervision requires exactly its payload identity and a valid timestamp".to_string(),
                    ));
                }
            }
            SupervisionObservation::LegacyTakeoverComplete { observed_at, .. } => {
                if observed_at.trim().is_empty() {
                    return Err(LauncherError::Conflict(
                        "legacy takeover supervision requires a timestamp".to_string(),
                    ));
                }
            }
            SupervisionObservation::Degraded {
                reason,
                warnings,
                observed_at,
                ..
            } => {
                if reason.trim().is_empty() || observed_at.trim().is_empty() {
                    return Err(LauncherError::Conflict(
                        "degraded supervision requires a reason and timestamp".to_string(),
                    ));
                }
                if warnings.iter().any(|warning| {
                    warning.code.trim().is_empty()
                        || warning.message.trim().is_empty()
                        || warning.first_observed_at.trim().is_empty()
                        || warning.last_attempted_at.trim().is_empty()
                        || warning.attempt_count == 0
                }) {
                    return Err(LauncherError::Conflict(
                        "degraded supervision warnings require stable evidence".to_string(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn validate_active_launch(active: &ActiveLaunchRecord) -> Result<()> {
    if active.launch_instance_id.trim().is_empty() || active.spawn_attempt_id.trim().is_empty() {
        return Err(LauncherError::Conflict(
            "active launch requires launch and spawn identities".to_string(),
        ));
    }
    let has_payload = active.payload_registration.is_some();
    if (active.phase == ActiveLaunchPhase::Running) != has_payload {
        return Err(LauncherError::Conflict(
            "active launch facts do not match its phase".to_string(),
        ));
    }
    if let Some(payload) = &active.payload_registration {
        if payload.release_id != active.selected.capsule().release_id
            || payload.launch_instance_id != active.launch_instance_id
            || payload.spawn_attempt_id != active.spawn_attempt_id
            || payload.process_group.leader != payload.payload
            || payload.process_group.pgid != payload.payload.pid
        {
            return Err(LauncherError::Conflict(
                "active launch payload registration does not match selection".to_string(),
            ));
        }
    }
    Ok(())
}

fn validate_runtime_generation(label: &str, generation: &RuntimeGeneration) -> Result<()> {
    if generation.release_id.trim().is_empty() || generation.launch_instance_id.trim().is_empty() {
        return Err(LauncherError::Conflict(format!(
            "{label} requires release and launch identities"
        )));
    }
    if generation.process_group.leader != generation.payload
        || generation.process_group.pgid != generation.payload.pid
    {
        return Err(LauncherError::Conflict(format!(
            "{label} process group does not match its payload identity"
        )));
    }
    Ok(())
}

fn validate_failure_projection(failure: &FailureProjection) -> Result<()> {
    if failure.activation_id.trim().is_empty()
        || failure.release_id.trim().is_empty()
        || failure.code.trim().is_empty()
        || failure.message.trim().is_empty()
        || !is_valid_rfc3339_timestamp(&failure.occurred_at)
    {
        return Err(LauncherError::Conflict(
            "last failure has invalid activation, release, timestamp, code, or message".to_string(),
        ));
    }
    if let Some(source) = &failure.source_generation {
        validate_runtime_generation("last failure source generation", source)?;
    }
    if let Some(failed) = &failure.failed {
        validate_capsule("last failure capsule", failed)?;
        if failed.release_id != failure.release_id {
            return Err(LauncherError::Conflict(
                "last failure capsule does not match its release".to_string(),
            ));
        }
    }
    if let Some(fallback) = &failure.fallback {
        validate_capsule("last failure fallback", fallback.capsule())?;
        if failure.fallback_release_id.as_deref() != Some(&fallback.capsule().release_id) {
            return Err(LauncherError::Conflict(
                "last failure fallback does not match its release".to_string(),
            ));
        }
    } else if failure.fallback_release_id.is_some() {
        return Err(LauncherError::Conflict(
            "last failure fallback release requires a fallback selection".to_string(),
        ));
    }
    Ok(())
}

fn is_valid_rfc3339_timestamp(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && DateTime::parse_from_rfc3339(value).is_ok()
}

fn validate_capsule(label: &str, capsule: &CapsuleRef) -> Result<()> {
    if capsule.release_id.trim().is_empty() {
        return Err(LauncherError::Conflict(format!(
            "{label} release id must not be empty"
        )));
    }
    if !capsule.root.is_absolute() || !capsule.entrypoint.is_absolute() {
        return Err(LauncherError::Conflict(format!(
            "{label} paths must be absolute"
        )));
    }
    if !capsule.entrypoint.starts_with(&capsule.root) {
        return Err(LauncherError::Conflict(format!(
            "{label} entrypoint must be inside its capsule root"
        )));
    }
    Ok(())
}

pub struct StateLock {
    #[cfg(unix)]
    _file: File,
    #[cfg(not(unix))]
    path: PathBuf,
}

impl StateLock {
    pub fn acquire(paths: &ControlPaths) -> Result<Self> {
        paths.ensure()?;
        #[cfg(unix)]
        {
            use std::os::fd::AsRawFd;
            let file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create(true)
                .open(&paths.state_lock)
                .map_err(|error| io_error(format!("open {}", paths.state_lock.display()), error))?;
            if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } != 0 {
                return Err(io_error(
                    format!("lock {}", paths.state_lock.display()),
                    std::io::Error::last_os_error(),
                ));
            }
            Ok(Self { _file: file })
        }
        #[cfg(not(unix))]
        {
            match std::fs::create_dir(&paths.state_lock) {
                Ok(()) => Ok(Self {
                    path: paths.state_lock.clone(),
                }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(
                    LauncherError::Conflict("another control state mutation is active".to_string()),
                ),
                Err(error) => Err(io_error(
                    format!("create {}", paths.state_lock.display()),
                    error,
                )),
            }
        }
    }
}

#[cfg(not(unix))]
impl Drop for StateLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir(&self.path);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ExecutorEpoch {
    pub revision: u64,
    pub executor_epoch: u64,
}

impl ExecutorEpoch {
    pub fn acquire_and_bump_epoch(paths: &ControlPaths, trusted_seed: TrustedSeed) -> Result<Self> {
        let _lock = StateLock::acquire(paths)?;
        let mut state =
            load_unlocked(paths)?.unwrap_or_else(|| ControlState::initialize(trusted_seed));
        state.executor_epoch = state
            .executor_epoch
            .checked_add(1)
            .ok_or_else(|| LauncherError::Conflict("executor epoch exhausted".to_string()))?;
        state.revision = state
            .revision
            .checked_add(1)
            .ok_or_else(|| LauncherError::Conflict("control revision exhausted".to_string()))?;
        state.validate()?;
        write_json_atomic(&paths.control, &state)?;
        Ok(Self {
            revision: state.revision,
            executor_epoch: state.executor_epoch,
        })
    }
}

pub fn cas_update<F>(
    paths: &ControlPaths,
    expected_revision: u64,
    expected_epoch: u64,
    update: F,
) -> Result<ControlState>
where
    F: FnOnce(&mut ControlState) -> Result<()>,
{
    let _lock = StateLock::acquire(paths)?;
    let mut state = load_unlocked(paths)?
        .ok_or_else(|| LauncherError::Conflict("control state is not initialized".to_string()))?;
    if state.revision != expected_revision || state.executor_epoch != expected_epoch {
        return Err(LauncherError::Conflict(format!(
            "control CAS mismatch: expected revision {expected_revision} epoch \
             {expected_epoch}, found revision {} epoch {}",
            state.revision, state.executor_epoch
        )));
    }
    update(&mut state)?;
    state.revision = state
        .revision
        .checked_add(1)
        .ok_or_else(|| LauncherError::Conflict("control revision exhausted".to_string()))?;
    state.validate()?;
    write_json_atomic(&paths.control, &state)?;
    Ok(state)
}

pub(crate) fn update_locked<F>(paths: &ControlPaths, update: F) -> Result<ControlState>
where
    F: FnOnce(&mut ControlState) -> Result<()>,
{
    let mut state = load_unlocked(paths)?
        .ok_or_else(|| LauncherError::Conflict("control state is not initialized".to_string()))?;
    update(&mut state)?;
    state.revision = state
        .revision
        .checked_add(1)
        .ok_or_else(|| LauncherError::Conflict("control revision exhausted".to_string()))?;
    state.validate()?;
    write_json_atomic(&paths.control, &state)?;
    Ok(state)
}

pub(crate) fn load_unlocked(paths: &ControlPaths) -> Result<Option<ControlState>> {
    let Some(mut value) = read_json_if_exists::<serde_json::Value>(&paths.control)? else {
        return Ok(None);
    };
    let schema_version = value
        .get("schemaVersion")
        .and_then(serde_json::Value::as_u64)
        .and_then(|version| u32::try_from(version).ok())
        .ok_or_else(|| {
            LauncherError::Conflict("control state has no valid schemaVersion".to_string())
        })?;
    if schema_version < CONTROL_SCHEMA_VERSION {
        migrate_control_shape(&mut value);
    } else if schema_version != CONTROL_SCHEMA_VERSION {
        return Err(LauncherError::Conflict(format!(
            "unsupported control schema {schema_version}"
        )));
    }
    let state = serde_json::from_value::<ControlState>(value)
        .map_err(|error| json_error(format!("parse {}", paths.control.display()), error))?;
    state.validate()?;
    Ok(Some(state))
}

fn migrate_control_shape(value: &mut serde_json::Value) {
    let Some(root) = value.as_object_mut() else {
        return;
    };
    root.insert(
        "schemaVersion".to_string(),
        serde_json::Value::from(CONTROL_SCHEMA_VERSION),
    );
    root.remove("committedSelection");
    root.remove("lastFailure");
    if let Some(active) = root
        .get_mut("activeLaunch")
        .and_then(serde_json::Value::as_object_mut)
    {
        active.remove("knownDescendants");
    }
    let observed_at = timestamp_now();
    let rfc3339_observed_at = rfc3339_timestamp_now();
    let previous_supervision = root
        .remove("supervision")
        .or_else(|| root.remove("supervisionGate"));
    let supervision = match previous_supervision {
        Some(mut value)
            if value.get("kind").and_then(serde_json::Value::as_str) == Some("blocked") =>
        {
            if let Some(object) = value.as_object_mut() {
                object.insert(
                    "kind".to_string(),
                    serde_json::Value::String("degraded".to_string()),
                );
                object.insert(
                    "observedAt".to_string(),
                    serde_json::Value::String(observed_at.clone()),
                );
                let reason = object
                    .get("reason")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("historical blocked supervision evidence")
                    .to_string();
                let mut warnings = object
                    .get("observedProcesses")
                    .and_then(serde_json::Value::as_array)
                    .map(|processes| {
                        processes
                            .iter()
                            .filter_map(|process| {
                                let identity = process.get("identity")?.clone();
                                Some(serde_json::json!({
                                    "code": "historical_blocked_supervision",
                                    "message": reason.clone(),
                                    "identity": identity,
                                    "firstObservedAt": observed_at.clone(),
                                    "lastAttemptedAt": observed_at.clone(),
                                    "attemptCount": 1
                                }))
                            })
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default();
                if warnings.is_empty() {
                    warnings.push(serde_json::json!({
                        "code": "historical_blocked_supervision",
                        "message": reason,
                        "firstObservedAt": observed_at.clone(),
                        "lastAttemptedAt": observed_at.clone(),
                        "attemptCount": 1
                    }));
                }
                object.insert("warnings".to_string(), serde_json::Value::Array(warnings));
            }
            value
        }
        Some(value)
            if value.get("kind").and_then(serde_json::Value::as_str)
                == Some("cooperative_observed_empty") =>
        {
            let generation = value
                .get("generation")
                .cloned()
                .and_then(|generation| {
                    serde_json::from_value::<RuntimeGeneration>(generation).ok()
                });
            if let Some(generation) = generation {
                let payload = generation.payload;
                serde_json::json!({
                    "kind": "direct_payload_observed_exited",
                    "generation": generation,
                    "observedIdentities": [payload],
                    "observedAt": rfc3339_observed_at
                })
            } else {
                serde_json::json!({
                    "kind": "unobserved",
                    "reason": "historical cooperative supervision could not be mapped to one exact direct payload identity",
                    "observedAt": observed_at
                })
            }
        }
        Some(value)
            if value.get("kind").and_then(serde_json::Value::as_str) == Some("degraded") =>
        {
            value
        }
        Some(value)
            if value.get("kind").and_then(serde_json::Value::as_str) == Some("unobserved") =>
        {
            value
        }
        _ => serde_json::json!({
            "kind": "unobserved",
            "reason": "legacy control state requires bounded managed-process takeover",
            "observedAt": observed_at
        }),
    };
    root.insert("supervision".to_string(), supervision);
    root.insert(
        "legacyTakeoverPending".to_string(),
        serde_json::Value::Bool(true),
    );
    root.remove("activation");
    if let Some(active) = root
        .get_mut("activeLaunch")
        .and_then(serde_json::Value::as_object_mut)
    {
        active.remove("guardRegistration");
        active.remove("startAuthorization");
        active.remove("readyExpectation");
        let has_payload = active.get("payloadRegistration").is_some();
        active.insert(
            "phase".to_string(),
            serde_json::Value::from(if has_payload {
                "running"
            } else {
                "spawn_planned"
            }),
        );
        if let Some(payload) = active
            .get_mut("payloadRegistration")
            .and_then(serde_json::Value::as_object_mut)
        {
            payload.remove("protocolVersion");
            payload.remove("guardRegistrationDigest");
        }
    }
}

fn timestamp_now() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .to_string()
}

fn rfc3339_timestamp_now() -> String {
    Utc::now().to_rfc3339()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_activation_state_migrates_to_a_running_direct_payload_record() {
        let mut value = serde_json::json!({
            "schemaVersion": 2,
            "activation": { "phase": "committed" },
            "activeLaunch": {
                "phase": "awaiting_readiness",
                "guardRegistration": { "pid": 1 },
                "startAuthorization": { "token": "old" },
                "readyExpectation": { "token": "old" },
                "payloadRegistration": {
                    "protocolVersion": 1,
                    "guardRegistrationDigest": "old"
                }
            }
        });

        migrate_control_shape(&mut value);

        assert_eq!(
            value["schemaVersion"].as_u64(),
            Some(u64::from(CONTROL_SCHEMA_VERSION))
        );
        assert!(value.get("activation").is_none());
        assert_eq!(value["activeLaunch"]["phase"], "running");
        assert!(value["activeLaunch"].get("guardRegistration").is_none());
        assert!(value["activeLaunch"].get("startAuthorization").is_none());
        assert!(value["activeLaunch"].get("readyExpectation").is_none());
        assert!(
            value["activeLaunch"]["payloadRegistration"]
                .get("protocolVersion")
                .is_none()
        );
        assert!(
            value["activeLaunch"]["payloadRegistration"]
                .get("guardRegistrationDigest")
                .is_none()
        );
    }

    #[test]
    fn complete_schema_three_state_migrates_with_active_generation_intact() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ControlPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let seed_root = temp.path().join("seed");
        let seed = CapsuleRef {
            release_id: "release-seed".to_string(),
            root: seed_root.clone(),
            entrypoint: seed_root.join("bin/runtime"),
            metadata: serde_json::Value::Null,
        };
        let payload = ProcessIdentity {
            pid: 123,
            start_identity: 456,
        };
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: seed.clone(),
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        state.active_launch = Some(ActiveLaunchRecord {
            selected: state.selected.clone(),
            launch_instance_id: "launch-1".to_string(),
            spawn_attempt_id: "spawn-1".to_string(),
            phase: ActiveLaunchPhase::Running,
            payload_registration: Some(PayloadRegistration {
                release_id: seed.release_id,
                launch_instance_id: "launch-1".to_string(),
                spawn_attempt_id: "spawn-1".to_string(),
                payload,
                process_group: ProcessGroupRecord {
                    leader: payload,
                    pgid: payload.pid,
                },
            }),
        });
        let mut value = serde_json::to_value(&state).expect("serialize state");
        value["schemaVersion"] = serde_json::Value::from(3);
        value.as_object_mut().expect("object").remove("supervision");
        value
            .as_object_mut()
            .expect("object")
            .remove("pendingSelection");
        write_json_atomic(&paths.control, &value).expect("write schema 3 state");

        let migrated = load_unlocked(&paths)
            .expect("load migrated")
            .expect("state");

        assert_eq!(migrated.schema_version, CONTROL_SCHEMA_VERSION);
        assert!(migrated.active_launch.is_some());
        assert!(matches!(
            migrated.supervision,
            SupervisionObservation::Unobserved { .. }
        ));
        assert!(migrated.legacy_takeover_pending);
    }

    #[test]
    fn historical_blocked_supervision_migrates_to_non_gating_degraded_evidence() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ControlPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        let identity = ProcessIdentity {
            pid: 42,
            start_identity: 9001,
        };
        let mut value = serde_json::to_value(&state).expect("serialize");
        value["schemaVersion"] = serde_json::Value::from(4);
        value.as_object_mut().expect("object").remove("supervision");
        value["supervisionGate"] = serde_json::json!({
            "kind": "blocked",
            "reason": "historical residual",
            "observedProcesses": [{
                "identity": identity,
                "parentPid": 1,
                "pgid": 42
            }]
        });
        write_json_atomic(&paths.control, &value).expect("write schema 4");

        state = load_unlocked(&paths).expect("load").expect("state");

        assert!(state.legacy_takeover_pending);
        assert!(matches!(
            state.supervision,
            SupervisionObservation::Degraded {
                ref reason,
                ref warnings,
                ..
            } if reason == "historical residual"
                && warnings.iter().any(|warning| warning.identity == Some(identity))
        ));
    }

    #[test]
    fn schema_five_migrates_without_fabricating_a_committed_selection_receipt() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ControlPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        let mut value = serde_json::to_value(state).expect("serialize");
        value["schemaVersion"] = serde_json::Value::from(5);
        value["committedSelection"] = serde_json::json!({
            "activationId": "untrusted-legacy-field"
        });
        write_json_atomic(&paths.control, &value).expect("write schema 5");

        let migrated = load_unlocked(&paths).expect("load").expect("state");

        assert_eq!(migrated.schema_version, CONTROL_SCHEMA_VERSION);
        assert!(migrated.committed_selection.is_none());
    }

    #[test]
    fn schema_six_observed_empty_migrates_only_the_exact_generation_payload() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ControlPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        let payload = ProcessIdentity {
            pid: 42,
            start_identity: 9001,
        };
        let descendant = ProcessIdentity {
            pid: 43,
            start_identity: 9002,
        };
        let generation = RuntimeGeneration {
            release_id: "release-seed".to_string(),
            launch_instance_id: "launch-1".to_string(),
            payload,
            process_group: ProcessGroupRecord {
                leader: payload,
                pgid: payload.pid,
            },
        };
        let mut value = serde_json::to_value(state).expect("serialize");
        value["schemaVersion"] = serde_json::Value::from(6);
        value["supervision"] = serde_json::json!({
            "kind": "cooperative_observed_empty",
            "generation": generation,
            "observedIdentities": [payload, descendant],
            "observedAt": "legacy"
        });
        write_json_atomic(&paths.control, &value).expect("write schema 6");

        let migrated = load_unlocked(&paths).expect("load").expect("state");

        assert!(matches!(
            migrated.supervision,
            SupervisionObservation::DirectPayloadObservedExited {
                generation: Some(ref migrated_generation),
                ref observed_identities,
                ref observed_at,
            } if migrated_generation == &generation
                && observed_identities == &vec![payload]
                && is_valid_rfc3339_timestamp(observed_at)
        ));
    }

    #[test]
    fn schema_six_observed_empty_without_generation_migrates_to_unobserved() {
        let temp = tempfile::tempdir().expect("tempdir");
        let paths = ControlPaths::new(temp.path().join("state"));
        paths.ensure().expect("paths");
        let state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        let mut value = serde_json::to_value(state).expect("serialize");
        value["schemaVersion"] = serde_json::Value::from(6);
        value["supervision"] = serde_json::json!({
            "kind": "cooperative_observed_empty",
            "observedIdentities": [
                {"pid": 42, "startIdentity": 9001},
                {"pid": 43, "startIdentity": 9002}
            ],
            "observedAt": "legacy"
        });
        write_json_atomic(&paths.control, &value).expect("write schema 6");

        let migrated = load_unlocked(&paths).expect("load").expect("state");

        assert!(matches!(
            migrated.supervision,
            SupervisionObservation::Unobserved { ref reason, .. }
                if reason.contains("could not be mapped")
        ));
    }

    #[test]
    fn direct_payload_exit_requires_one_matching_identity_and_valid_timestamp() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        let payload = ProcessIdentity {
            pid: 42,
            start_identity: 9001,
        };
        let generation = RuntimeGeneration {
            release_id: "release-seed".to_string(),
            launch_instance_id: "launch-1".to_string(),
            payload,
            process_group: ProcessGroupRecord {
                leader: payload,
                pgid: payload.pid,
            },
        };
        state.supervision = SupervisionObservation::DirectPayloadObservedExited {
            generation: Some(generation.clone()),
            observed_identities: vec![payload],
            observed_at: "2026-11-04T00:00:00Z".to_string(),
        };
        state.validate().expect("valid exact payload evidence");

        state.supervision = SupervisionObservation::DirectPayloadObservedExited {
            generation: Some(generation.clone()),
            observed_identities: vec![
                payload,
                ProcessIdentity {
                    pid: 43,
                    start_identity: 9002,
                },
            ],
            observed_at: "2026-11-04T00:00:00Z".to_string(),
        };
        assert!(state.validate().is_err());

        state.supervision = SupervisionObservation::DirectPayloadObservedExited {
            generation: Some(generation),
            observed_identities: vec![payload],
            observed_at: "not-a-timestamp".to_string(),
        };
        assert!(state.validate().is_err());
    }

    #[test]
    fn committed_selection_receipt_requires_a_bounded_rfc3339_timestamp() {
        let temp = tempfile::tempdir().expect("tempdir");
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "release-seed".to_string(),
                root: temp.path().join("seed"),
                entrypoint: temp.path().join("seed/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: temp.path().join("outer.app"),
            metadata: serde_json::Value::Null,
        });
        state.revision = 1;
        state.committed_selection = Some(CommittedSelectionReceipt {
            activation_id: "activation-1".to_string(),
            candidate: CapsuleRef {
                release_id: "release-candidate".to_string(),
                root: temp.path().join("candidate"),
                entrypoint: temp.path().join("candidate/bin/runtime"),
                metadata: serde_json::Value::Null,
            },
            source_generation: None,
            committed_at: "not-rfc3339".to_string(),
            control_revision: 1,
        });

        assert!(matches!(state.validate(), Err(LauncherError::Conflict(_))));

        state
            .committed_selection
            .as_mut()
            .expect("receipt")
            .committed_at = "2026-10-11T00:00:00.000Z".to_string();
        assert!(state.validate().is_ok());
    }
}

pub(crate) fn read_json_if_exists<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(LauncherError::Conflict(format!(
                "control file must not be a symlink: {}",
                path.display()
            )));
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(LauncherError::Conflict(format!(
                "control path is not a regular file: {}",
                path.display()
            )));
        }
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(format!("inspect {}", path.display()), error)),
    }
    let bytes =
        std::fs::read(path).map_err(|error| io_error(format!("read {}", path.display()), error))?;
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|error| json_error(format!("parse {}", path.display()), error))
}

pub(crate) fn write_json_atomic<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let parent = path.parent().ok_or_else(|| {
        LauncherError::InvalidRequest(format!("{} has no parent directory", path.display()))
    })?;
    std::fs::create_dir_all(parent)
        .map_err(|error| io_error(format!("create {}", parent.display()), error))?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| {
            LauncherError::InvalidRequest(format!("invalid control path {}", path.display()))
        })?;
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
    let bytes = serde_json::to_vec_pretty(value)
        .map_err(|error| json_error("serialize control state", error))?;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options
        .open(&temporary)
        .map_err(|error| io_error(format!("create {}", temporary.display()), error))?;
    let result = (|| {
        file.write_all(&bytes)
            .map_err(|error| io_error(format!("write {}", temporary.display()), error))?;
        file.write_all(b"\n")
            .map_err(|error| io_error(format!("write {}", temporary.display()), error))?;
        file.sync_all()
            .map_err(|error| io_error(format!("sync {}", temporary.display()), error))?;
        std::fs::rename(&temporary, path)
            .map_err(|error| io_error(format!("replace {}", path.display()), error))?;
        File::open(parent)
            .and_then(|directory| directory.sync_all())
            .map_err(|error| io_error(format!("sync {}", parent.display()), error))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}
