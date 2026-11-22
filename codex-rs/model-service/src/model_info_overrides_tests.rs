use crate::manager::ModelsManager;
use model_service_api::ModelMetadataOverride;
use model_service_api::ModelsManagerConfig;
use model_service_api::RefreshStrategy;
use pretty_assertions::assert_eq;
use protocol::openai_models::TruncationPolicyConfig;
use tempfile::TempDir;

use super::TestModelsEndpoint;
use super::openai_manager_for_tests;
use super::remote_model;

fn catalog_model_with_compaction_limit(limit: i64) -> protocol::openai_models::ModelInfo {
    let mut model = remote_model("custom-model", "Custom Model", /*priority*/ 0);
    model.auto_compact_token_limit = Some(limit);
    model
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_model_info_without_tool_output_override() {
    let codex_home = TempDir::new().expect("create temp dir");
    let config = ModelsManagerConfig::default();
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );

    let model_info = manager.get_model_info("gpt-5.2", &config).await;

    assert_eq!(
        model_info.truncation_policy,
        TruncationPolicyConfig::bytes(/*limit*/ 10_000)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn offline_model_info_with_tool_output_override() {
    let codex_home = TempDir::new().expect("create temp dir");
    let config = ModelsManagerConfig {
        tool_output_token_limit: Some(123),
        ..Default::default()
    };
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(Vec::new()),
    );

    let model_info = manager.get_model_info("gpt-5.4", &config).await;

    assert_eq!(
        model_info.truncation_policy,
        TruncationPolicyConfig::tokens(/*limit*/ 123)
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn model_metadata_override_updates_context_and_compaction_limits() {
    let codex_home = TempDir::new().expect("create temp dir");
    let config = ModelsManagerConfig {
        model_context_window: Some(64_000),
        model_auto_compact_token_limit: Some(80_000),
        model_metadata_overrides: vec![ModelMetadataOverride {
            model: "custom-model".to_string(),
            provider: None,
            context_window: Some(128_000),
            max_context_window: Some(256_000),
            auto_compact_token_limit: Some(90_000),
            auto_compact_byte_limit: Some(6_000_000),
            max_request_bytes: None,
        }],
        ..Default::default()
    };
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(vec![vec![catalog_model_with_compaction_limit(70_000)]]),
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("catalog refresh succeeds");

    let model_info = manager.get_model_info("custom-model", &config).await;

    assert_eq!(model_info.context_window, Some(128_000));
    assert_eq!(model_info.max_context_window, Some(256_000));
    assert_eq!(model_info.auto_compact_token_limit(), Some(90_000));
    assert_eq!(model_info.auto_compact_byte_limit(), Some(6_000_000));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn global_compaction_limit_applies_without_per_model_override() {
    let codex_home = TempDir::new().expect("create temp dir");
    let config = ModelsManagerConfig {
        model_auto_compact_token_limit: Some(80_000),
        ..Default::default()
    };
    let manager = openai_manager_for_tests(
        codex_home.path().to_path_buf(),
        TestModelsEndpoint::new(vec![vec![catalog_model_with_compaction_limit(70_000)]]),
    );
    manager
        .refresh_available_models(RefreshStrategy::Online)
        .await
        .expect("catalog refresh succeeds");

    let model_info = manager.get_model_info("custom-model", &config).await;

    assert_eq!(model_info.auto_compact_token_limit(), Some(80_000));
}
