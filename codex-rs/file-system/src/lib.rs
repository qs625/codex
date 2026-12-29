use utils_absolute_path::AbsolutePathBuf;
use protocol::config_types::WindowsSandboxLevel;
use protocol::models::PermissionProfile;
use protocol::models::SandboxEnforcement;
use protocol::permissions::FileSystemPath;
use protocol::permissions::FileSystemSandboxKind;
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::permissions::FileSystemSpecialPath;
use protocol::permissions::NetworkSandboxPolicy;
use protocol::protocol::SandboxPolicy;
use std::future::Future;
use std::io;
use std::path::Path;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::LazyLock;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

#[doc(hidden)]
pub const MAX_READ_FILE_BYTES: u64 = 512 * 1024 * 1024;

pub static LOCAL_FS: LazyLock<Arc<dyn ExecutorFileSystem>> =
    LazyLock::new(|| -> Arc<dyn ExecutorFileSystem> { Arc::new(LocalFileSystem) });

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CreateDirectoryOptions {
    pub recursive: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RemoveOptions {
    pub recursive: bool,
    pub force: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CopyOptions {
    pub recursive: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMetadata {
    pub is_directory: bool,
    pub is_file: bool,
    pub is_symlink: bool,
    pub created_at_ms: i64,
    pub modified_at_ms: i64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub size_bytes: u64,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub modified_at_ns: u64,
}

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

fn local_metadata_pair(path: &Path) -> io::Result<(std::fs::Metadata, std::fs::Metadata)> {
    let symlink_metadata = std::fs::symlink_metadata(path)?;
    let metadata = if symlink_metadata.file_type().is_symlink() {
        std::fs::metadata(path)?
    } else {
        symlink_metadata.clone()
    };
    Ok((metadata, symlink_metadata))
}

fn local_canonical_identity(path: &Path) -> io::Result<AbsolutePathBuf> {
    AbsolutePathBuf::try_from(std::fs::canonicalize(path)?)
}

pub fn file_metadata_from_std(
    metadata: &std::fs::Metadata,
    symlink_metadata: &std::fs::Metadata,
) -> FileMetadata {
    FileMetadata {
        is_directory: metadata.is_dir(),
        is_file: metadata.is_file(),
        is_symlink: symlink_metadata.file_type().is_symlink(),
        created_at_ms: metadata.created().ok().map_or(0, system_time_to_unix_ms),
        modified_at_ms: metadata.modified().ok().map_or(0, system_time_to_unix_ms),
        size_bytes: metadata.len(),
        modified_at_ns: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |duration| {
                u64::try_from(duration.as_nanos()).unwrap_or(u64::MAX)
            }),
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadDirectoryEntry {
    pub file_name: String,
    pub is_directory: bool,
    pub is_file: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSystemSandboxContext {
    pub permissions: PermissionProfile,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<AbsolutePathBuf>,
    pub windows_sandbox_level: WindowsSandboxLevel,
    #[serde(default)]
    pub windows_sandbox_private_desktop: bool,
    #[serde(default)]
    pub use_legacy_landlock: bool,
}

impl FileSystemSandboxContext {
    pub fn from_legacy_sandbox_policy(sandbox_policy: SandboxPolicy, cwd: AbsolutePathBuf) -> Self {
        let file_system_sandbox_policy =
            FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(&sandbox_policy, &cwd);
        let permissions = PermissionProfile::from_runtime_permissions_with_enforcement(
            SandboxEnforcement::from_legacy_sandbox_policy(&sandbox_policy),
            &file_system_sandbox_policy,
            NetworkSandboxPolicy::from(&sandbox_policy),
        );
        Self::from_permission_profile_with_cwd(permissions, cwd)
    }

    pub fn from_permission_profile(permissions: PermissionProfile) -> Self {
        Self::from_permissions_and_cwd(permissions, /*cwd*/ None)
    }

    pub fn from_permission_profile_with_cwd(
        permissions: PermissionProfile,
        cwd: AbsolutePathBuf,
    ) -> Self {
        Self::from_permissions_and_cwd(permissions, Some(cwd))
    }

    fn from_permissions_and_cwd(
        permissions: PermissionProfile,
        cwd: Option<AbsolutePathBuf>,
    ) -> Self {
        Self {
            permissions,
            cwd,
            windows_sandbox_level: WindowsSandboxLevel::Disabled,
            windows_sandbox_private_desktop: false,
            use_legacy_landlock: false,
        }
    }

    pub fn should_run_in_sandbox(&self) -> bool {
        let file_system_policy = self.permissions.file_system_sandbox_policy();
        matches!(file_system_policy.kind, FileSystemSandboxKind::Restricted)
            && !file_system_policy.has_full_disk_write_access()
    }

    pub fn has_cwd_dependent_permissions(&self) -> bool {
        let file_system_policy = self.permissions.file_system_sandbox_policy();
        file_system_policy_has_cwd_dependent_entries(&file_system_policy)
    }

    pub fn drop_cwd_if_unused(mut self) -> Self {
        if !self.has_cwd_dependent_permissions() {
            self.cwd = None;
        }
        self
    }
}

fn file_system_policy_has_cwd_dependent_entries(
    file_system_policy: &FileSystemSandboxPolicy,
) -> bool {
    file_system_policy
        .entries
        .iter()
        .any(|entry| match &entry.path {
            FileSystemPath::GlobPattern { pattern } => !Path::new(pattern).is_absolute(),
            FileSystemPath::Special {
                value: FileSystemSpecialPath::ProjectRoots { .. },
            } => true,
            FileSystemPath::Path { .. } | FileSystemPath::Special { .. } => false,
        })
}

pub type FileSystemResult<T> = io::Result<T>;
pub type FileSystemFuture<'a, T> = Pin<Box<dyn Future<Output = FileSystemResult<T>> + Send + 'a>>;

/// Abstract filesystem access used by components that may operate locally or via
/// a remote executor.
pub trait ExecutorFileSystem: Send + Sync {
    /// Returns a stable cache namespace when this filesystem can share
    /// process-local cached file reads safely. Implementations backed by an
    /// injected or remote source should leave this as `None`.
    fn cache_namespace(&self) -> Option<&'static str> {
        None
    }

    /// Returns a stable identity for deduplicating paths on this filesystem.
    ///
    /// Remote implementations may keep the original path when their protocol
    /// does not expose canonicalization. Callers must continue using the
    /// original path for I/O.
    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        _sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        Box::pin(async move { Ok(path.clone()) })
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>>;

    /// Reads a file and decodes it as UTF-8 text.
    fn read_file_text<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, String> {
        Box::pin(async move {
            let bytes = self.read_file(path, sandbox).await?;
            String::from_utf8(bytes).map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
        })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()>;

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        create_directory_options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()>;

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata>;

    /// Returns metadata and the canonical identity in one filesystem round-trip
    /// when the implementation can do both without re-entering the async
    /// filesystem layer.
    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        Box::pin(async move {
            let metadata = self.get_metadata(path, sandbox).await?;
            let identity = self
                .canonicalize_identity(path, sandbox)
                .await
                .unwrap_or_else(|_| path.clone());
            Ok((metadata, identity))
        })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>>;

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        remove_options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()>;

    fn copy<'a>(
        &'a self,
        source_path: &'a AbsolutePathBuf,
        destination_path: &'a AbsolutePathBuf,
        copy_options: CopyOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()>;
}

/// Unsandboxed local filesystem implementation for loaders and other local-only
/// runtime code.
#[derive(Clone, Copy, Debug, Default)]
pub struct LocalFileSystem;

impl ExecutorFileSystem for LocalFileSystem {
    fn cache_namespace(&self) -> Option<&'static str> {
        Some("local")
    }

    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone();
            run_blocking_read(move || local_canonical_identity(path.as_path())).await
        })
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone();
            run_blocking_read(move || read_file_bounded(path.as_path())).await
        })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            std::fs::write(path.as_path(), contents)
        })
    }

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            if options.recursive {
                std::fs::create_dir_all(path.as_path())?;
            } else {
                std::fs::create_dir(path.as_path())?;
            }
            Ok(())
        })
    }

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone();
            run_blocking_read(move || {
                let (metadata, symlink_metadata) = local_metadata_pair(path.as_path())?;
                Ok(file_metadata_from_std(&metadata, &symlink_metadata))
            })
            .await
        })
    }

    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone();
            run_blocking_read(move || {
                let (metadata, symlink_metadata) = local_metadata_pair(path.as_path())?;
                let identity =
                    local_canonical_identity(path.as_path()).unwrap_or_else(|_| path.clone());
                Ok((file_metadata_from_std(&metadata, &symlink_metadata), identity))
            })
            .await
        })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone();
            run_blocking_read(move || {
                let mut entries = Vec::new();
                for entry in std::fs::read_dir(path.as_path())? {
                    let entry = entry?;
                    let Ok(metadata) = std::fs::metadata(entry.path()) else {
                        continue;
                    };
                    entries.push(ReadDirectoryEntry {
                        file_name: entry.file_name().to_string_lossy().into_owned(),
                        is_directory: metadata.is_dir(),
                        is_file: metadata.is_file(),
                    });
                }
                Ok(entries)
            })
            .await
        })
    }

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            match std::fs::symlink_metadata(path.as_path()) {
                Ok(metadata) => {
                    let file_type = metadata.file_type();
                    if file_type.is_dir() {
                        if options.recursive {
                            std::fs::remove_dir_all(path.as_path())?;
                        } else {
                            std::fs::remove_dir(path.as_path())?;
                        }
                    } else {
                        std::fs::remove_file(path.as_path())?;
                    }
                    Ok(())
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound && options.force => Ok(()),
                Err(err) => Err(err),
            }
        })
    }

    fn copy<'a>(
        &'a self,
        source_path: &'a AbsolutePathBuf,
        destination_path: &'a AbsolutePathBuf,
        options: CopyOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let metadata = std::fs::symlink_metadata(source_path.as_path())?;
            let file_type = metadata.file_type();

            if file_type.is_dir() {
                if !options.recursive {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "fs/copy requires recursive: true when sourcePath is a directory",
                    ));
                }
                if destination_is_same_or_descendant_of_source(
                    source_path.as_path(),
                    destination_path.as_path(),
                )? {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidInput,
                        "fs/copy cannot copy a directory to itself or one of its descendants",
                    ));
                }
                copy_dir_recursive(source_path.as_path(), destination_path.as_path())?;
                return Ok(());
            }

            if file_type.is_symlink() {
                copy_symlink(source_path.as_path(), destination_path.as_path())?;
                return Ok(());
            }

            if file_type.is_file() {
                std::fs::copy(source_path.as_path(), destination_path.as_path())?;
                return Ok(());
            }

            Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "fs/copy only supports regular files, directories, and symlinks",
            ))
        })
    }
}

#[doc(hidden)]
pub fn reject_sandbox_context(sandbox: Option<&FileSystemSandboxContext>) -> io::Result<()> {
    if sandbox.is_some() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "direct filesystem operations do not accept sandbox context",
        ));
    }
    Ok(())
}

/// Run a blocking local read off the async runtime's worker threads.
///
/// `LocalFileSystem` reads are real blocking syscalls; running them inline in an
/// `async move` block stalls the current tokio worker and defeats the bounded
/// concurrency used by plugin/skill loading. `spawn_blocking` moves the work to
/// the runtime's blocking pool so concurrent callers actually overlap.
///
/// `spawn_blocking` requires a tokio runtime. Callers that poll these futures on
/// a non-tokio executor (e.g. `futures::executor::block_on`) would otherwise
/// panic, so fall back to running inline when no runtime handle is available.
/// That fallback preserves the previous behavior exactly; it only forfeits the
/// offloading, never correctness.
async fn run_blocking_read<T, F>(op: F) -> io::Result<T>
where
    T: Send + 'static,
    F: FnOnce() -> io::Result<T> + Send + 'static,
{
    match tokio::runtime::Handle::try_current() {
        Ok(handle) => match handle.spawn_blocking(op).await {
            Ok(result) => result,
            Err(join_err) => Err(io::Error::other(format!(
                "filesystem blocking task failed: {join_err}"
            ))),
        },
        Err(_) => op(),
    }
}

/// Reads a regular file with a bounded byte budget.
///
/// The file is opened once and read through `take(MAX_READ_FILE_BYTES + 1)` so
/// a file that grows between the metadata check and the read still cannot
/// exceed the limit. Non-regular files (FIFOs, devices, sockets) are rejected
/// before reading so the call cannot block on a special file.
#[doc(hidden)]
pub fn read_file_bounded(path: &Path) -> io::Result<Vec<u8>> {
    use std::io::Read;
    // Reject special files (FIFOs, devices, sockets) before opening: opening a
    // FIFO blocks until a writer appears.
    let metadata = std::fs::metadata(path)?;
    if !metadata.is_file() {
        return Err(not_regular_file_error(path));
    }
    if metadata.len() > MAX_READ_FILE_BYTES {
        return Err(too_large_error());
    }
    let file = std::fs::File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(not_regular_file_error(path));
    }
    let mut bytes = Vec::new();
    let mut limited = file.take(MAX_READ_FILE_BYTES + 1);
    limited.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_READ_FILE_BYTES {
        return Err(too_large_error());
    }
    Ok(bytes)
}

fn not_regular_file_error(path: &Path) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("not a regular file: {}", path.display()),
    )
}

fn too_large_error() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidInput,
        format!("file is too large to read: limit is {MAX_READ_FILE_BYTES} bytes"),
    )
}

#[doc(hidden)]
pub fn copy_dir_recursive(source: &Path, target: &Path) -> io::Result<()> {
    std::fs::create_dir_all(target)?;
    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let source_path = entry.path();
        let target_path = target.join(entry.file_name());
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            copy_dir_recursive(&source_path, &target_path)?;
        } else if file_type.is_file() {
            std::fs::copy(&source_path, &target_path)?;
        } else if file_type.is_symlink() {
            copy_symlink(&source_path, &target_path)?;
        }
    }
    Ok(())
}

#[doc(hidden)]
pub fn destination_is_same_or_descendant_of_source(
    source: &Path,
    destination: &Path,
) -> io::Result<bool> {
    let source = std::fs::canonicalize(source)?;
    let destination = resolve_existing_path(destination)?;
    Ok(destination.starts_with(&source))
}

#[doc(hidden)]
pub fn resolve_existing_path(path: &Path) -> io::Result<PathBuf> {
    let mut unresolved_suffix = Vec::new();
    let mut existing_path = path;
    while !existing_path.exists() {
        let Some(file_name) = existing_path.file_name() else {
            break;
        };
        unresolved_suffix.push(file_name.to_os_string());
        let Some(parent) = existing_path.parent() else {
            break;
        };
        existing_path = parent;
    }

    let mut resolved = std::fs::canonicalize(existing_path)?;
    for file_name in unresolved_suffix.iter().rev() {
        resolved.push(file_name);
    }
    Ok(resolved)
}

#[doc(hidden)]
pub fn copy_symlink(source: &Path, target: &Path) -> io::Result<()> {
    let link_target = std::fs::read_link(source)?;
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&link_target, target)
    }
    #[cfg(windows)]
    {
        if symlink_points_to_directory(source)? {
            std::os::windows::fs::symlink_dir(&link_target, target)
        } else {
            std::os::windows::fs::symlink_file(&link_target, target)
        }
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = link_target;
        let _ = target;
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "copying symlinks is unsupported on this platform",
        ))
    }
}

#[cfg(windows)]
#[doc(hidden)]
pub fn symlink_points_to_directory(source: &Path) -> io::Result<bool> {
    use std::os::windows::fs::FileTypeExt;

    Ok(std::fs::symlink_metadata(source)?
        .file_type()
        .is_symlink_dir())
}

#[doc(hidden)]
fn system_time_to_unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_millis()).ok())
        .unwrap_or(0)
}
