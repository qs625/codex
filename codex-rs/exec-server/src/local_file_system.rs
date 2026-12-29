use utils_absolute_path::AbsolutePathBuf;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LazyLock;
use tokio::io;

use crate::CopyOptions;
use crate::CreateDirectoryOptions;
use crate::ExecServerRuntimePaths;
use crate::ExecutorFileSystem;
use crate::FileMetadata;
use crate::FileSystemFuture;
use crate::FileSystemResult;
use crate::FileSystemSandboxContext;
use crate::ReadDirectoryEntry;
use crate::RemoveOptions;
use crate::sandboxed_file_system::SandboxedFileSystem;
use file_system::copy_dir_recursive;
use file_system::copy_symlink;
use file_system::destination_is_same_or_descendant_of_source;
use file_system::file_metadata_from_std;
use file_system::read_file_bounded;
use file_system::reject_sandbox_context;
use file_system::resolve_existing_path;

pub static LOCAL_FS: LazyLock<Arc<dyn ExecutorFileSystem>> =
    LazyLock::new(|| -> Arc<dyn ExecutorFileSystem> { Arc::new(LocalFileSystem::unsandboxed()) });

#[derive(Clone, Default)]
pub(crate) struct DirectFileSystem;

#[derive(Clone, Default)]
pub(crate) struct UnsandboxedFileSystem {
    file_system: DirectFileSystem,
}

#[derive(Clone, Default)]
pub struct LocalFileSystem {
    unsandboxed: UnsandboxedFileSystem,
    sandboxed: Option<SandboxedFileSystem>,
}

impl LocalFileSystem {
    pub fn unsandboxed() -> Self {
        Self {
            unsandboxed: UnsandboxedFileSystem::default(),
            sandboxed: None,
        }
    }

    pub fn with_runtime_paths(runtime_paths: ExecServerRuntimePaths) -> Self {
        Self {
            unsandboxed: UnsandboxedFileSystem::default(),
            sandboxed: Some(SandboxedFileSystem::new(runtime_paths)),
        }
    }

    fn sandboxed(&self) -> io::Result<&SandboxedFileSystem> {
        self.sandboxed.as_ref().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "sandboxed filesystem operations require configured runtime paths",
            )
        })
    }

    fn file_system_for<'a>(
        &'a self,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> io::Result<(
        &'a dyn ExecutorFileSystem,
        Option<&'a FileSystemSandboxContext>,
    )> {
        if sandbox.is_some_and(FileSystemSandboxContext::should_run_in_sandbox) {
            Ok((self.sandboxed()?, sandbox))
        } else {
            Ok((&self.unsandboxed, sandbox))
        }
    }
}

impl ExecutorFileSystem for LocalFileSystem {
    fn cache_namespace(&self) -> Option<&'static str> {
        (self.sandboxed.is_none()).then_some("local")
    }

    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.canonicalize_identity(path, sandbox).await
        })
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.read_file(path, sandbox).await
        })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.write_file(path, contents, sandbox).await
        })
    }

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.create_directory(path, options, sandbox).await
        })
    }

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.get_metadata(path, sandbox).await
        })
    }

    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.get_metadata_and_identity(path, sandbox).await
        })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.read_directory(path, sandbox).await
        })
    }

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system.remove(path, options, sandbox).await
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
            let (file_system, sandbox) = self.file_system_for(sandbox)?;
            file_system
                .copy(source_path, destination_path, options, sandbox)
                .await
        })
    }
}

impl ExecutorFileSystem for UnsandboxedFileSystem {
    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .canonicalize_identity(path, /*sandbox*/ None)
                .await
        })
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system.read_file(path, /*sandbox*/ None).await
        })
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .write_file(path, contents, /*sandbox*/ None)
                .await
        })
    }

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .create_directory(path, options, /*sandbox*/ None)
                .await
        })
    }

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system.get_metadata(path, /*sandbox*/ None).await
        })
    }

    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .get_metadata_and_identity(path, /*sandbox*/ None)
                .await
        })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        Box::pin(async move {
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .read_directory(path, /*sandbox*/ None)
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
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .remove(path, options, /*sandbox*/ None)
                .await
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
            reject_platform_sandbox_context(sandbox)?;
            self.file_system
                .copy(
                    source_path,
                    destination_path,
                    options,
                    /*sandbox*/ None,
                )
                .await
        })
    }
}

impl ExecutorFileSystem for DirectFileSystem {
    fn canonicalize_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, AbsolutePathBuf> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            AbsolutePathBuf::try_from(tokio::fs::canonicalize(path.as_path()).await?)
        })
    }

    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone().into_path_buf();
            tokio::task::spawn_blocking(move || read_file_bounded(path.as_path()))
                .await
                .map_err(io::Error::other)?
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
            tokio::fs::write(path.as_path(), contents).await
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
                tokio::fs::create_dir_all(path.as_path()).await?;
            } else {
                tokio::fs::create_dir(path.as_path()).await?;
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
            let symlink_metadata = tokio::fs::symlink_metadata(path.as_path()).await?;
            let metadata = if symlink_metadata.file_type().is_symlink() {
                tokio::fs::metadata(path.as_path()).await?
            } else {
                symlink_metadata.clone()
            };
            Ok(file_metadata_from_std(&metadata, &symlink_metadata))
        })
    }

    fn get_metadata_and_identity<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, (FileMetadata, AbsolutePathBuf)> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let path = path.clone().into_path_buf();
            tokio::task::spawn_blocking(move || {
                let symlink_metadata = std::fs::symlink_metadata(path.as_path())?;
                let metadata = if symlink_metadata.file_type().is_symlink() {
                    std::fs::metadata(path.as_path())?
                } else {
                    symlink_metadata.clone()
                };
                let identity = std::fs::canonicalize(path.as_path())
                    .ok()
                    .and_then(|canonical| AbsolutePathBuf::try_from(canonical).ok())
                    .unwrap_or_else(|| {
                        AbsolutePathBuf::try_from(path.as_path())
                            .expect("DirectFileSystem path is absolute")
                    });
                Ok((file_metadata_from_std(&metadata, &symlink_metadata), identity))
            })
            .await
            .map_err(io::Error::other)?
        })
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            let mut entries = Vec::new();
            let mut read_dir = tokio::fs::read_dir(path.as_path()).await?;
            while let Some(entry) = read_dir.next_entry().await? {
                let Ok(metadata) = tokio::fs::metadata(entry.path()).await else {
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
    }

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        Box::pin(async move {
            reject_sandbox_context(sandbox)?;
            match tokio::fs::symlink_metadata(path.as_path()).await {
                Ok(metadata) => {
                    let file_type = metadata.file_type();
                    if file_type.is_dir() {
                        if options.recursive {
                            tokio::fs::remove_dir_all(path.as_path()).await?;
                        } else {
                            tokio::fs::remove_dir(path.as_path()).await?;
                        }
                    } else {
                        tokio::fs::remove_file(path.as_path()).await?;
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
            let source_path = source_path.to_path_buf();
            let destination_path = destination_path.to_path_buf();
            tokio::task::spawn_blocking(move || -> FileSystemResult<()> {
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
            .await
            .map_err(|err| io::Error::other(format!("filesystem task failed: {err}")))?
        })
    }
}

fn reject_platform_sandbox_context(sandbox: Option<&FileSystemSandboxContext>) -> io::Result<()> {
    if sandbox.is_some_and(FileSystemSandboxContext::should_run_in_sandbox) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "sandboxed filesystem operations require configured runtime paths",
        ));
    }
    Ok(())
}

pub(crate) fn current_sandbox_cwd() -> io::Result<PathBuf> {
    let cwd = std::env::current_dir()
        .map_err(|err| io::Error::other(format!("failed to read current dir: {err}")))?;
    resolve_existing_path(cwd.as_path())
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use std::os::unix::fs::symlink;

    #[test]
    fn resolve_existing_path_handles_symlink_parent_dotdot_escape() -> io::Result<()> {
        let temp_dir = tempfile::TempDir::new()?;
        let allowed_dir = temp_dir.path().join("allowed");
        let outside_dir = temp_dir.path().join("outside");
        std::fs::create_dir_all(&allowed_dir)?;
        std::fs::create_dir_all(&outside_dir)?;
        symlink(&outside_dir, allowed_dir.join("link"))?;

        let resolved = resolve_existing_path(
            allowed_dir
                .join("link")
                .join("..")
                .join("secret.txt")
                .as_path(),
        )?;

        assert_eq!(
            resolved,
            resolve_existing_path(temp_dir.path())?.join("secret.txt")
        );
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn symlink_points_to_directory_handles_dangling_directory_symlinks() -> io::Result<()> {
        use std::os::windows::fs::symlink_dir;

        let temp_dir = tempfile::TempDir::new()?;
        let source_dir = temp_dir.path().join("source");
        let link_path = temp_dir.path().join("source-link");
        std::fs::create_dir(&source_dir)?;

        if symlink_dir(&source_dir, &link_path).is_err() {
            return Ok(());
        }

        std::fs::remove_dir(&source_dir)?;

        assert_eq!(
            file_system::symlink_points_to_directory(&link_path)?,
            true
        );
        Ok(())
    }
}
