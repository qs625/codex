#![cfg(unix)]

mod capsule;
mod control;
mod migration;
mod process;
mod seed;
mod supervisor;

pub use capsule::CapsuleEntry;
pub use capsule::CapsuleLaunch;
pub use capsule::CapsuleManifest;
pub use capsule::CapsuleRecord;
pub use capsule::CapsuleTarget;
pub use capsule::CooperativeExecutableFingerprint;
pub use capsule::ImportRequest;
pub use capsule::VerifiedCapsuleEntry;
pub use capsule::compute_release_id;
pub use capsule::compute_release_preimage;
pub use capsule::fingerprint_verified_entry;
pub use capsule::verify_capsule_entry;
pub use control::CapsuleRef;
pub use control::CommittedSelectionReceipt;
pub use control::ControlState;
pub use control::FailureProjection;
pub use control::SelectedRuntime;
pub use control::TrustedSeed;
pub use process::ProcessIdentity;
pub use process::process_group_exists;
pub use supervisor::LauncherPaths;
pub use supervisor::RunOutcome;
pub use supervisor::SelectCandidateResult;
pub use supervisor::Status;

use serde::Deserialize;
use serde::Serialize;
use std::path::Path;
use std::path::PathBuf;

pub type Result<T> = std::result::Result<T, LauncherError>;

pub const LAUNCHER_PROTOCOL_VERSION: u32 = 1;
pub const RENDERER_READINESS_CAPABILITY: &str = "renderer_readiness_candidate_commit_v1";

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherCapabilities {
    pub protocol_version: u32,
    pub capabilities: Vec<String>,
}

pub fn capabilities() -> LauncherCapabilities {
    LauncherCapabilities {
        protocol_version: LAUNCHER_PROTOCOL_VERSION,
        capabilities: vec![RENDERER_READINESS_CAPABILITY.to_string()],
    }
}

#[derive(Debug, thiserror::Error)]
pub enum LauncherError {
    #[error("{context}: {source}")]
    Io {
        context: String,
        #[source]
        source: std::io::Error,
    },
    #[error("{context}: {source}")]
    Json {
        context: String,
        #[source]
        source: serde_json::Error,
    },
    #[error("invalid request: {0}")]
    InvalidRequest(String),
    #[error("invalid capsule: {0}")]
    InvalidArtifact(String),
    #[error("launcher state conflict: {0}")]
    Conflict(String),
    #[error("runtime lifecycle blocked: {0}")]
    Blocked(String),
    #[error("runtime launch failed: {0}")]
    Launch(String),
    #[error("unsupported runtime operation: {0}")]
    Unsupported(String),
}

pub(crate) fn io_error(context: impl Into<String>, source: std::io::Error) -> LauncherError {
    LauncherError::Io {
        context: context.into(),
        source,
    }
}

pub(crate) fn json_error(context: impl Into<String>, source: serde_json::Error) -> LauncherError {
    LauncherError::Json {
        context: context.into(),
        source,
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SelectCandidateRequest {
    pub schema_version: u32,
    pub activation_id: String,
    pub target: CapsuleTarget,
    #[serde(default)]
    pub reason: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ArmCandidateRequest {
    pub schema_version: u32,
    pub activation_id: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CandidateReadyRequest {
    pub schema_version: u32,
    pub activation_id: String,
    pub release_id: String,
    pub launch_instance_id: String,
    pub spawn_attempt_id: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PayloadCapsuleIdentity {
    pub state_root: PathBuf,
    pub capsule_root: PathBuf,
    pub release_id: String,
    pub launch_instance_id: String,
    pub spawn_attempt_id: String,
}

pub struct CooperativeCapsuleSpawnGuard {
    _state_lock: control::StateLock,
    identity: PayloadCapsuleIdentity,
    target: CapsuleTarget,
    fixed_entry: String,
    verified_entry: VerifiedCapsuleEntry,
    fingerprint: CooperativeExecutableFingerprint,
}

impl CooperativeCapsuleSpawnGuard {
    pub fn verified_entry(&self) -> &VerifiedCapsuleEntry {
        &self.verified_entry
    }

    pub fn confirm(&self) -> Result<CooperativeExecutableFingerprint> {
        let verified_entry =
            verify_payload_capsule_entry(&self.identity, &self.target, &self.fixed_entry)?;
        let fingerprint = fingerprint_verified_entry(&verified_entry)?;
        if verified_entry != self.verified_entry || fingerprint != self.fingerprint {
            return Err(LauncherError::Conflict(
                "Runtime Capsule executable changed during cooperative spawn".to_string(),
            ));
        }
        Ok(fingerprint)
    }
}

/// Holds the Launcher control-state mutation lock across use-time tuple
/// verification and direct process creation. Call [`CooperativeCapsuleSpawnGuard::confirm`]
/// immediately after spawn. Confirmation deliberately borrows the guard so a
/// caller can retain the lock through deterministic cleanup on failure; drop
/// the guard before performing MCP initialization.
///
/// This is a cooperative same-UID race guard, not hostile same-UID attestation.
pub fn begin_cooperative_capsule_spawn(
    identity: PayloadCapsuleIdentity,
    target: CapsuleTarget,
    fixed_entry: impl Into<String>,
) -> Result<CooperativeCapsuleSpawnGuard> {
    let paths = LauncherPaths::new(identity.state_root.clone());
    let state_lock = control::StateLock::acquire(&paths.control)?;
    let fixed_entry = fixed_entry.into();
    let verified_entry = verify_payload_capsule_entry(&identity, &target, &fixed_entry)?;
    let fingerprint = fingerprint_verified_entry(&verified_entry)?;
    Ok(CooperativeCapsuleSpawnGuard {
        _state_lock: state_lock,
        identity,
        target,
        fixed_entry,
        verified_entry,
        fingerprint,
    })
}

/// Verifies that a payload-provided tuple names the launch generation reserved
/// in control state, then returns a point-in-time verified capsule entry.
///
/// The active launch may still be `SpawnPlanned`: Launcher durably reserves the
/// exact tuple before spawning the payload and records process identity only
/// after spawn. This function does not prove that the caller is that process
/// and its result must not be used as an authorization decision.
pub fn verify_payload_capsule_entry(
    identity: &PayloadCapsuleIdentity,
    target: &CapsuleTarget,
    fixed_entry: &str,
) -> Result<VerifiedCapsuleEntry> {
    let paths = LauncherPaths::new(identity.state_root.clone());
    let launcher_status = status(&paths)?;
    let active = launcher_status
        .control
        .active_launch
        .as_ref()
        .ok_or_else(|| {
            LauncherError::Conflict("active Runtime launch is unavailable".to_string())
        })?;
    let selected = active.selected.capsule();
    if launcher_status.control.selected.capsule() != selected
        || selected.root != identity.capsule_root
        || selected.release_id != identity.release_id
        || active.launch_instance_id != identity.launch_instance_id
        || active.spawn_attempt_id != identity.spawn_attempt_id
    {
        return Err(LauncherError::Conflict(
            "Runtime payload identity does not match the active Launcher generation".to_string(),
        ));
    }
    if let Some(payload) = &active.payload_registration
        && (payload.release_id != identity.release_id
            || payload.launch_instance_id != identity.launch_instance_id
            || payload.spawn_attempt_id != identity.spawn_attempt_id)
    {
        return Err(LauncherError::Conflict(
            "Runtime payload identity does not match the active Launcher generation".to_string(),
        ));
    }
    verify_capsule_entry(
        &identity.capsule_root,
        &identity.release_id,
        target,
        fixed_entry,
    )
}

pub fn read_request<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes =
        std::fs::read(path).map_err(|error| io_error(format!("read {}", path.display()), error))?;
    serde_json::from_slice(&bytes)
        .map_err(|error| json_error(format!("parse {}", path.display()), error))
}

pub fn select_candidate(
    paths: &LauncherPaths,
    request_path: &Path,
) -> Result<SelectCandidateResult> {
    supervisor::select_candidate(paths, read_request(request_path)?)
}

pub fn arm_candidate(paths: &LauncherPaths, request_path: &Path) -> Result<SelectCandidateResult> {
    supervisor::arm_candidate(paths, read_request(request_path)?)
}

pub fn candidate_ready(
    paths: &LauncherPaths,
    request_path: &Path,
) -> Result<SelectCandidateResult> {
    supervisor::candidate_ready(paths, read_request(request_path)?)
}

pub fn status(paths: &LauncherPaths) -> Result<Status> {
    supervisor::status(paths)
}

pub fn run(
    paths: &LauncherPaths,
    outer_bundle: &Path,
    target: CapsuleTarget,
    launcher_path: &Path,
) -> Result<RunOutcome> {
    supervisor::run(paths, outer_bundle, target, launcher_path)
}

pub fn state_root(explicit: Option<PathBuf>) -> Result<PathBuf> {
    resolve_state_root(
        explicit,
        std::env::var_os("RUNTIME_CAPSULE_LAUNCHER_HOME").map(PathBuf::from),
        std::env::var_os("MORPHEUS_HOME").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
    )
}

fn resolve_state_root(
    explicit: Option<PathBuf>,
    launcher_home: Option<PathBuf>,
    morpheus_home: Option<PathBuf>,
    home: Option<PathBuf>,
) -> Result<PathBuf> {
    explicit
        .or(launcher_home)
        .or_else(|| morpheus_home.map(|home| home.join("runtime-launcher")))
        .or_else(|| home.map(|home| home.join(".morpheus/runtime-launcher")))
        .ok_or_else(|| LauncherError::InvalidRequest("launcher home is unavailable".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_home_resolution_has_installed_defaults() {
        let explicit = PathBuf::from("/explicit");
        assert_eq!(
            resolve_state_root(
                Some(explicit.clone()),
                Some(PathBuf::from("/launcher")),
                Some(PathBuf::from("/morpheus")),
                Some(PathBuf::from("/home")),
            )
            .expect("explicit"),
            explicit
        );
        assert_eq!(
            resolve_state_root(
                None,
                Some(PathBuf::from("/launcher")),
                Some(PathBuf::from("/morpheus")),
                Some(PathBuf::from("/home")),
            )
            .expect("launcher"),
            PathBuf::from("/launcher")
        );
        assert_eq!(
            resolve_state_root(
                None,
                None,
                Some(PathBuf::from("/morpheus")),
                Some(PathBuf::from("/home")),
            )
            .expect("configured home"),
            PathBuf::from("/morpheus/runtime-launcher")
        );
        assert_eq!(
            resolve_state_root(None, None, None, Some(PathBuf::from("/home"))).expect("user home"),
            PathBuf::from("/home/.morpheus/runtime-launcher")
        );
    }

    #[test]
    fn capabilities_advertise_renderer_readiness_commit_protocol() {
        assert_eq!(
            capabilities(),
            LauncherCapabilities {
                protocol_version: 1,
                capabilities: vec!["renderer_readiness_candidate_commit_v1".to_string()],
            }
        );
    }
}
