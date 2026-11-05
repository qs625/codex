use crate::LauncherError;
use crate::Result;
use crate::io_error;
use crate::json_error;
use crate::process::ProcessIdentity;
use chrono::DateTime;
use serde::Deserialize;
use serde::Serialize;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

pub const CONTROL_SCHEMA_VERSION: u32 = 9;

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

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DirectChild {
    pub release_id: String,
    #[serde(flatten)]
    pub identity: ProcessIdentity,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct LastDiagnostic {
    pub release_id: String,
    pub code: String,
    pub message: String,
    pub occurred_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ControlState {
    pub schema_version: u32,
    pub revision: u64,
    pub trusted_seed: TrustedSeed,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_current: Option<CapsuleRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub external_previous: Option<CapsuleRef>,
    pub selected: SelectedRuntime,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direct_child: Option<DirectChild>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_diagnostic: Option<LastDiagnostic>,
}

impl ControlState {
    pub fn initialize(trusted_seed: TrustedSeed) -> Self {
        Self {
            schema_version: CONTROL_SCHEMA_VERSION,
            revision: 0,
            selected: SelectedRuntime::seed(trusted_seed.capsule.clone()),
            trusted_seed,
            external_current: None,
            external_previous: None,
            direct_child: None,
            last_diagnostic: None,
        }
    }

    pub fn load(paths: &ControlPaths) -> Result<Option<Self>> {
        load_unlocked(paths)
    }

    pub fn load_or_initialize(paths: &ControlPaths, trusted_seed: TrustedSeed) -> Result<Self> {
        let _lock = StateLock::acquire(paths)?;
        if let Some(state) = load_unlocked(paths)? {
            write_json_atomic(&paths.control, &state)?;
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
                "external previous requires external current".to_string(),
            ));
        }
        if self
            .external_current
            .as_ref()
            .map(|value| &value.release_id)
            == self
                .external_previous
                .as_ref()
                .map(|value| &value.release_id)
            && self.external_current.is_some()
        {
            return Err(LauncherError::Conflict(
                "external current and previous must differ".to_string(),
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
                    "selected external does not match external current".to_string(),
                ));
            }
            _ => {}
        }
        if let Some(child) = &self.direct_child
            && child.release_id.trim().is_empty()
        {
            return Err(LauncherError::Conflict(
                "direct child requires a release id".to_string(),
            ));
        }
        if let Some(diagnostic) = &self.last_diagnostic
            && (diagnostic.release_id.trim().is_empty()
                || diagnostic.release_id.len() > 256
                || diagnostic.code.trim().is_empty()
                || diagnostic.code.len() > 128
                || diagnostic.message.trim().is_empty()
                || diagnostic.message.len() > 2048
                || !is_valid_rfc3339_timestamp(&diagnostic.occurred_at))
        {
            return Err(LauncherError::Conflict(
                "last diagnostic is invalid or unbounded".to_string(),
            ));
        }
        Ok(())
    }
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

fn is_valid_rfc3339_timestamp(value: &str) -> bool {
    !value.is_empty() && value.len() <= 64 && DateTime::parse_from_rfc3339(value).is_ok()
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
                    LauncherError::Conflict("another control mutation is active".to_string()),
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
    let Some(old) = value.as_object() else {
        return;
    };
    let trusted_seed = old
        .get("trustedSeed")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    let mut external_current = old.get("externalCurrent").cloned();
    let mut external_previous = old.get("externalPrevious").cloned();
    let selected = old.get("selected").cloned().unwrap_or_else(
        || serde_json::json!({"kind": "seed", "capsule": trusted_seed.get("capsule").cloned()}),
    );
    if selected.get("kind").and_then(serde_json::Value::as_str) == Some("external") {
        external_current = selected.get("capsule").cloned().or(external_current);
    }
    if capsule_release_id(external_current.as_ref())
        == capsule_release_id(external_previous.as_ref())
    {
        external_previous = None;
    }
    let direct_child = old
        .get("activeLaunch")
        .and_then(|active| active.get("payloadRegistration"))
        .and_then(|payload| {
            Some(serde_json::json!({
                "releaseId": payload.get("releaseId")?,
                "pid": payload.get("payload")?.get("pid")?,
                "startIdentity": payload.get("payload")?.get("startIdentity")?,
            }))
        });
    let last_diagnostic = old.get("lastFailure").and_then(|failure| {
        let occurred_at = failure
            .get("occurredAt")
            .and_then(serde_json::Value::as_str)
            .filter(|value| is_valid_rfc3339_timestamp(value))
            .map(str::to_string)
            .unwrap_or_else(|| chrono::Utc::now().to_rfc3339());
        Some(serde_json::json!({
            "releaseId": truncate_json_string(failure.get("releaseId")?, 256),
            "code": truncate_json_string(failure.get("code")?, 128),
            "message": truncate_json_string(failure.get("message")?, 2048),
            "occurredAt": occurred_at,
        }))
    });
    let revision = old
        .get("revision")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_default();
    *value = serde_json::json!({
        "schemaVersion": CONTROL_SCHEMA_VERSION,
        "revision": revision,
        "trustedSeed": trusted_seed,
        "externalCurrent": external_current,
        "externalPrevious": external_previous,
        "selected": selected,
        "directChild": direct_child,
        "lastDiagnostic": last_diagnostic,
    });
}

fn capsule_release_id(value: Option<&serde_json::Value>) -> Option<&str> {
    value?.get("releaseId").and_then(serde_json::Value::as_str)
}

fn truncate_json_string(value: &serde_json::Value, max_len: usize) -> String {
    value
        .as_str()
        .unwrap_or("historical Runtime failure")
        .chars()
        .take(max_len)
        .collect()
}

pub(crate) fn read_json_if_exists<T: serde::de::DeserializeOwned>(
    path: &Path,
) -> Result<Option<T>> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(io_error(format!("read {}", path.display()), error)),
    };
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_state_migrates_only_durable_facts() {
        let mut value = serde_json::json!({
            "schemaVersion": 7,
            "revision": 4,
            "trustedSeed": {
                "capsule": {
                    "releaseId": "seed",
                    "root": "/seed",
                    "entrypoint": "/seed/run",
                    "metadata": null
                },
                "trustAnchor": "/outer",
                "metadata": null
            },
            "externalCurrent": {
                "releaseId": "current",
                "root": "/current",
                "entrypoint": "/current/run",
                "metadata": null
            },
            "selected": {
                "kind": "external",
                "capsule": {
                    "releaseId": "current",
                    "root": "/current",
                    "entrypoint": "/current/run",
                    "metadata": null
                }
            },
            "activeLaunch": {
                "phase": "running",
                "launchInstanceId": "discard",
                "spawnAttemptId": "discard",
                "payloadRegistration": {
                    "releaseId": "current",
                    "payload": {"pid": 42, "startIdentity": 9},
                    "processGroup": {"pgid": 42}
                }
            },
            "pendingSelection": {"activationId": "discard"},
            "committedSelection": {"activationId": "discard"},
            "supervision": {"kind": "degraded"},
            "legacyTakeoverPending": true
        });

        migrate_control_shape(&mut value);

        assert_eq!(value["schemaVersion"], CONTROL_SCHEMA_VERSION);
        assert_eq!(value["directChild"]["pid"], 42);
        let serialized = serde_json::to_string(&value).expect("serialize");
        for removed in [
            "pendingSelection",
            "committedSelection",
            "activeLaunch",
            "phase",
            "generation",
            "supervision",
            "legacyTakeoverPending",
            "processGroup",
        ] {
            assert!(!serialized.contains(removed), "retained {removed}");
        }
    }

    #[test]
    fn diagnostic_is_bounded() {
        let diagnostic = LastDiagnostic {
            release_id: "release".to_string(),
            code: "failed".to_string(),
            message: "x".repeat(2049),
            occurred_at: chrono::Utc::now().to_rfc3339(),
        };
        let mut state = ControlState::initialize(TrustedSeed {
            capsule: CapsuleRef {
                release_id: "seed".to_string(),
                root: "/seed".into(),
                entrypoint: "/seed/run".into(),
                metadata: serde_json::Value::Null,
            },
            trust_anchor: "/outer".into(),
            metadata: serde_json::Value::Null,
        });
        state.last_diagnostic = Some(diagnostic);
        assert!(state.validate().is_err());
    }
}
