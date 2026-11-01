use super::*;
use compact_service_api::CompactMemoryRole;
use compact_service_api::CompactReplacementFile;
use pretty_assertions::assert_eq;
use tempfile::TempDir;

#[tokio::test]
async fn reads_configured_replacement_files_without_missing_file_errors() {
    let tempdir = TempDir::new().expect("create temp dir");
    let cwd = AbsolutePathBuf::try_from(tempdir.path().to_path_buf()).expect("abs cwd");
    let service = FsCompactService::new();
    tokio::fs::create_dir_all(cwd.join(".morpheus").join("memory").as_path())
        .await
        .expect("create memory dir");
    tokio::fs::write(
        cwd.join(".morpheus")
            .join("memory")
            .join("current-work.md")
            .as_path(),
        "# Current Work\n\n## Current Goal\n- 切换 compact 主流程到 memory 中心",
    )
    .await
    .expect("write current work");

    let bundle = service
        .read_memory_bundle(&[
            CompactReplacementFile {
                path: cwd.join(".morpheus").join("memory").join("current-work.md"),
                role: CompactMemoryRole::CurrentWork,
                label: None,
                token_limit: 1_500,
            },
            CompactReplacementFile {
                path: cwd.join(".morpheus").join("memory").join("missing.md"),
                role: CompactMemoryRole::Custom,
                label: Some("missing".to_string()),
                token_limit: 1_500,
            },
        ])
        .await
        .expect("read bundle");

    assert_eq!(bundle.snapshots.len(), 1);
    assert_eq!(bundle.snapshots[0].label, "current work");
    assert!(
        bundle.snapshots[0]
            .content
            .contains("切换 compact 主流程到 memory 中心")
    );
}

#[tokio::test]
async fn read_memory_bundle_truncates_oversized_memory_files() {
    let tempdir = TempDir::new().expect("create temp dir");
    let cwd = AbsolutePathBuf::try_from(tempdir.path().to_path_buf()).expect("abs cwd");
    tokio::fs::create_dir_all(cwd.join(".morpheus").join("memory").as_path())
        .await
        .expect("create memory dir");
    let oversized = "事实 ".repeat(3_000);
    tokio::fs::write(
        cwd.join(".morpheus")
            .join("memory")
            .join("user-preferences.md")
            .as_path(),
        &oversized,
    )
    .await
    .expect("write user preferences");

    let service = FsCompactService::new();
    let bundle = service
        .read_memory_bundle(&[CompactReplacementFile {
            path: cwd
                .join(".morpheus")
                .join("memory")
                .join("user-preferences.md"),
            role: CompactMemoryRole::UserPreferences,
            label: None,
            token_limit: 1_500,
        }])
        .await
        .expect("read bundle");

    let truncated = &bundle.snapshots[0].content;
    assert!(truncated.len() < oversized.len());
}
