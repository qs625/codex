use super::*;
use compact_service_api::CompactMemoryRole;
use compact_service_api::CompactReplacementFile;
use compact_service_api::ReplacementHistoryInput;
use pretty_assertions::assert_eq;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use tempfile::TempDir;

fn user_message(text: &str) -> ResponseItem {
    ResponseItem::Message {
        id: None,
        role: "user".to_string(),
        content: vec![ContentItem::InputText {
            text: text.to_string(),
        }],
        phase: None,
    }
}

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

#[test]
fn replacement_history_only_keeps_recent_real_user_messages() {
    let service = FsCompactService::new();
    let history = service.build_replacement_history(ReplacementHistoryInput {
        initial_context: Vec::new(),
        memory_bundle: CompactMemoryBundle {
            snapshots: vec![
                compact_service_api::CompactMemorySnapshot {
                    role: CompactMemoryRole::UserPreferences,
                    label: "user preferences".to_string(),
                    content: "# User Preferences\n- 全程中文".to_string(),
                },
                compact_service_api::CompactMemorySnapshot {
                    role: CompactMemoryRole::ProjectUnderstanding,
                    label: "project understanding".to_string(),
                    content: "# Project Understanding\n- typed display".to_string(),
                },
                compact_service_api::CompactMemorySnapshot {
                    role: CompactMemoryRole::CurrentWork,
                    label: "current work".to_string(),
                    content: "# Current Work\n- compact".to_string(),
                },
            ],
        },
        recent_real_user_messages: vec!["最近一次真实用户消息".to_string()],
        final_output: Some("compact 最后一条输出".to_string()),
    });

    assert_eq!(history.len(), 2);
    let message_texts = history
        .into_iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } => Some((
                role,
                content
                    .into_iter()
                    .filter_map(|content_item| match content_item {
                        ContentItem::InputText { text } | ContentItem::OutputText { text } => {
                            Some(text)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        message_texts,
        vec![
            ("user".to_string(), "最近一次真实用户消息".to_string()),
            ("assistant".to_string(), "compact 最后一条输出".to_string()),
        ]
    );
}

#[test]
fn replacement_history_preserves_initial_context_and_caps_recent_user_messages() {
    let service = FsCompactService::new();
    let history = service.build_replacement_history(ReplacementHistoryInput {
        initial_context: vec![user_message("已有上下文")],
        memory_bundle: CompactMemoryBundle {
            snapshots: vec![compact_service_api::CompactMemorySnapshot {
                role: CompactMemoryRole::CurrentWork,
                label: "current work".to_string(),
                content: "# Current Work\n- 不应再复制进 history".to_string(),
            }],
        },
        recent_real_user_messages: vec![
            "较早的真实用户消息".to_string(),
            "倒数第二条真实用户消息".to_string(),
            "最近一条真实用户消息".to_string(),
        ],
        final_output: Some("compact 最后一条输出".to_string()),
    });

    let message_texts = history
        .into_iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } => Some((
                role,
                content
                    .into_iter()
                    .filter_map(|content_item| match content_item {
                        ContentItem::InputText { text } | ContentItem::OutputText { text } => {
                            Some(text)
                        }
                        _ => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n"),
            )),
            _ => None,
        })
        .collect::<Vec<_>>();

    assert_eq!(
        message_texts,
        vec![
            ("user".to_string(), "已有上下文".to_string()),
            ("user".to_string(), "倒数第二条真实用户消息".to_string()),
            ("user".to_string(), "最近一条真实用户消息".to_string()),
            ("assistant".to_string(), "compact 最后一条输出".to_string()),
        ]
    );
}
