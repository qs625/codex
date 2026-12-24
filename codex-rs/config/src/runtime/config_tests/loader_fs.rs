use super::*;
use file_system::CopyOptions;
use file_system::CreateDirectoryOptions;
use file_system::ExecutorFileSystem;
use file_system::FileMetadata;
use file_system::FileSystemFuture;
use file_system::FileSystemSandboxContext;
use file_system::LOCAL_FS;
use file_system::ReadDirectoryEntry;
use file_system::RemoveOptions;
use std::io;
use std::sync::Arc;
use std::sync::Mutex;

/// Delegates to the local filesystem but records `create_directory` calls and
/// can inject failures for the directory-creation and file-read paths so the
/// loader's filesystem abstraction can be exercised deterministically.
struct RecordingFs {
    inner: Arc<dyn ExecutorFileSystem>,
    create_error: Option<io::ErrorKind>,
    created_dirs: Mutex<Vec<AbsolutePathBuf>>,
    fail_read_path: Option<AbsolutePathBuf>,
}

impl RecordingFs {
    fn new() -> Self {
        Self {
            inner: LOCAL_FS.clone(),
            create_error: None,
            created_dirs: Mutex::new(Vec::new()),
            fail_read_path: None,
        }
    }

    fn failing_create_directory(kind: io::ErrorKind) -> Self {
        Self {
            create_error: Some(kind),
            ..Self::new()
        }
    }

    fn failing_read(path: AbsolutePathBuf) -> Self {
        Self {
            fail_read_path: Some(path),
            ..Self::new()
        }
    }
}

impl ExecutorFileSystem for RecordingFs {
    fn read_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<u8>> {
        self.inner.read_file(path, sandbox)
    }

    fn read_file_text<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, String> {
        let fail = self.fail_read_path.as_ref().is_some_and(|p| p == path);
        if fail {
            return Box::pin(async move { Err(io::Error::from(io::ErrorKind::PermissionDenied)) });
        }
        self.inner.read_file_text(path, sandbox)
    }

    fn write_file<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        contents: Vec<u8>,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner.write_file(path, contents, sandbox)
    }

    fn create_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: CreateDirectoryOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.created_dirs
            .lock()
            .expect("created_dirs mutex poisoned")
            .push(path.clone());
        if let Some(kind) = self.create_error {
            return Box::pin(async move { Err(io::Error::from(kind)) });
        }
        self.inner.create_directory(path, options, sandbox)
    }

    fn get_metadata<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, FileMetadata> {
        self.inner.get_metadata(path, sandbox)
    }

    fn read_directory<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, Vec<ReadDirectoryEntry>> {
        self.inner.read_directory(path, sandbox)
    }

    fn remove<'a>(
        &'a self,
        path: &'a AbsolutePathBuf,
        options: RemoveOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner.remove(path, options, sandbox)
    }

    fn copy<'a>(
        &'a self,
        source_path: &'a AbsolutePathBuf,
        destination_path: &'a AbsolutePathBuf,
        options: CopyOptions,
        sandbox: Option<&'a FileSystemSandboxContext>,
    ) -> FileSystemFuture<'a, ()> {
        self.inner
            .copy(source_path, destination_path, options, sandbox)
    }
}

#[tokio::test]
async fn config_load_survives_memories_directory_creation_failure() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let memories_root = codex_home.path().join("memories").abs();
    let fs = RecordingFs::failing_create_directory(io::ErrorKind::PermissionDenied);

    let config = Config::load_config_with_layer_stack(
        &fs,
        ConfigToml::default(),
        ConfigOverrides {
            sandbox_mode: Some(SandboxMode::WorkspaceWrite),
            ..Default::default()
        },
        codex_home.abs(),
        ConfigLayerStack::default(),
    )
    .await?;

    assert_eq!(
        fs.created_dirs
            .lock()
            .expect("created_dirs mutex poisoned")
            .as_slice(),
        std::slice::from_ref(&memories_root),
        "memories directory creation should go through the injected filesystem"
    );
    assert!(
        !memories_root.as_path().exists(),
        "the loader must not fall back to creating the directory on local disk"
    );
    assert!(
        config
            .startup_warnings
            .iter()
            .any(|warning| warning.contains("failed to create memories directory")),
        "expected a startup warning, got {:?}",
        config.startup_warnings
    );
    if !cfg!(target_os = "windows") {
        match &config.legacy_sandbox_policy() {
            SandboxPolicy::WorkspaceWrite { writable_roots, .. } => {
                assert!(
                    writable_roots.contains(&memories_root),
                    "memories root should still be an internal writable root"
                );
            }
            other => panic!("expected workspace-write policy, got {other:?}"),
        }
    }

    Ok(())
}

#[tokio::test]
async fn model_catalog_read_uses_injected_filesystem() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let catalog_path = codex_home.path().join("catalog.json").abs();
    let mut catalog = bundled_models_response()
        .unwrap_or_else(|err| panic!("bundled models.json should parse: {err}"));
    catalog.models = catalog.models.into_iter().take(1).collect();
    std::fs::write(
        catalog_path.as_path(),
        serde_json::to_string(&catalog).expect("serialize catalog"),
    )?;

    // A real file exists on disk, but the injected filesystem denies reading
    // it: the loader must report the injected error instead of silently
    // reading from local disk.
    let fs = RecordingFs::failing_read(catalog_path.clone());
    let err = Config::load_config_with_layer_stack(
        &fs,
        ConfigToml {
            model_catalog_json: Some(catalog_path.clone()),
            ..Default::default()
        },
        ConfigOverrides::default(),
        codex_home.abs(),
        ConfigLayerStack::default(),
    )
    .await
    .expect_err("model catalog read should use the injected filesystem");
    assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    assert!(
        err.to_string().contains("failed to read model_catalog_json path"),
        "unexpected error: {err}"
    );

    Ok(())
}

#[tokio::test]
async fn show_raw_agent_reasoning_override_wins_over_config() -> std::io::Result<()> {
    let codex_home = TempDir::new()?;
    let config = Config::load_from_base_config_with_overrides(
        ConfigToml {
            show_raw_agent_reasoning: Some(false),
            ..Default::default()
        },
        ConfigOverrides {
            show_raw_agent_reasoning: Some(true),
            ..Default::default()
        },
        codex_home.abs(),
    )
    .await?;
    assert!(config.show_raw_agent_reasoning);

    let config = Config::load_from_base_config_with_overrides(
        ConfigToml {
            show_raw_agent_reasoning: Some(true),
            ..Default::default()
        },
        ConfigOverrides::default(),
        codex_home.abs(),
    )
    .await?;
    assert!(config.show_raw_agent_reasoning);

    let config = Config::load_from_base_config_with_overrides(
        ConfigToml::default(),
        ConfigOverrides::default(),
        codex_home.abs(),
    )
    .await?;
    assert!(!config.show_raw_agent_reasoning);

    Ok(())
}
