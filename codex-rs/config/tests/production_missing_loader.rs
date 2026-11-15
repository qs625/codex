use codex_utils_absolute_path::AbsolutePathBuf;
use config_service::ConfigBuilder;
use config_service::LoaderOverrides;
use config_service::load_config_as_toml_with_cli_and_load_options;
use std::io;

const MISSING_LOADER_MESSAGE: &str =
    "ConfigBuilder requires a ConfigLayerLoader; composition roots must inject one";

fn assert_missing_loader(error: io::Error) {
    assert_eq!(error.kind(), io::ErrorKind::Other);
    assert_eq!(error.to_string(), MISSING_LOADER_MESSAGE);
}

#[tokio::test]
async fn ordinary_config_builder_requires_injected_loader() {
    let home_dir = tempfile::tempdir().expect("create codex home");
    let cwd_dir = tempfile::tempdir().expect("create working directory");
    let home = home_dir.path().canonicalize().expect("absolute codex home");
    let cwd = cwd_dir
        .path()
        .canonicalize()
        .expect("absolute working directory");
    assert!(home.is_absolute());
    assert!(cwd.is_absolute());

    let result = ConfigBuilder::default()
        .codex_home(home)
        .fallback_cwd(Some(cwd))
        .build()
        .await;

    match result {
        Err(error) => assert_missing_loader(error),
        Ok(_) => panic!("ordinary config must reject a missing injected loader"),
    }
}

#[tokio::test]
async fn ordinary_config_toml_loader_requires_injected_loader() {
    let home_dir = tempfile::tempdir().expect("create codex home");
    let cwd_dir = tempfile::tempdir().expect("create working directory");
    let home = home_dir.path().canonicalize().expect("absolute codex home");
    let cwd = cwd_dir
        .path()
        .canonicalize()
        .expect("absolute working directory");
    assert!(home.is_absolute());
    let cwd = AbsolutePathBuf::from_absolute_path(cwd).expect("absolute working directory");

    let result = load_config_as_toml_with_cli_and_load_options(
        &home,
        Some(&cwd),
        Vec::new(),
        LoaderOverrides::default(),
    )
    .await;

    match result {
        Err(error) => assert_missing_loader(error),
        Ok(_) => panic!("ordinary config must reject a missing injected loader"),
    }
}
