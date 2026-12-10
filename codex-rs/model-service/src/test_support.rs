//! Test-only helpers exposed for dependent crate tests.
//!
//! Production code should not depend on this module.

use crate::bundled_models_response;
use crate::model_info::construct_model_info_from_candidates;
use model_service_api::ModelsManagerConfig;
use model_service_api::ModelProviderInfo;
use protocol::config_types::ModelProviderAuthInfo;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::ModelPreset;
use std::num::NonZeroU64;

/// Build a provider whose auth is a shell command, for command-auth tests.
#[expect(clippy::expect_used, reason = "test fixture built from fixed literals")]
pub fn provider_info_with_command_auth() -> ModelProviderInfo {
    ModelProviderInfo {
        auth: Some(ModelProviderAuthInfo {
            command: "print-token".to_string(),
            args: Vec::new(),
            timeout_ms: NonZeroU64::new(5_000).expect("timeout should be non-zero"),
            refresh_interval_ms: 300_000,
            cwd: std::env::current_dir()
                .expect("current dir should be available")
                .try_into()
                .expect("current dir should be absolute"),
        }),
        requires_openai_auth: false,
        ..ModelProviderInfo::create_openai_provider(/*base_url*/ None)
    }
}

/// Get model identifier without consulting remote state or cache.
pub fn get_model_offline_for_tests(model: Option<&str>) -> String {
    if let Some(model) = model {
        return model.to_string();
    }
    let mut response = bundled_models_response().unwrap_or_default();
    response.models.sort_by_key(|a| a.priority);
    let presets: Vec<ModelPreset> = response.models.into_iter().map(Into::into).collect();
    presets
        .iter()
        .find(|preset| preset.show_in_picker)
        .or_else(|| presets.first())
        .map(|preset| preset.model.clone())
        .unwrap_or_default()
}

/// Build `ModelInfo` without consulting remote state or cache.
pub fn construct_model_info_offline_for_tests(
    model: &str,
    config: &ModelsManagerConfig,
) -> ModelInfo {
    let candidates: &[ModelInfo] = if let Some(model_catalog) = config.model_catalog.as_ref() {
        &model_catalog.models
    } else {
        &[]
    };
    construct_model_info_from_candidates(model, candidates, config)
}

/// Build the configured fallback catalog a scoped provider serves on its first
/// turn, before any `/models` refresh lands.
///
/// Mirrors `ConfiguredModelProvider::models_manager` for the cold-cache path so
/// dependent crate tests can assert the first turn sees the same capability
/// bits the provider will later advertise.
pub fn configured_fallback_models_for_tests(
    provider_id: &str,
    model_metadata_overrides: &[model_service_api::ModelMetadataOverride],
) -> Vec<ModelInfo> {
    let defaults = crate::provider_runtime::sparse_model_defaults_for_tests(provider_id);
    crate::provider_runtime::configured_fallback_models(
        provider_id,
        defaults.as_ref(),
        model_metadata_overrides,
    )
}
