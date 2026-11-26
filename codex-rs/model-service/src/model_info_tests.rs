use super::*;
use crate::bundled_models_response;
use model_service_api::ModelsManagerConfig;
use pretty_assertions::assert_eq;

const LEGACY_ARTIFACT_TOKEN: &str = concat!("MORPHEUS", "_ARTIFACT");

#[test]
fn reasoning_summaries_override_true_enables_support() {
    let model = model_info_from_slug("unknown-model");
    let config = ModelsManagerConfig {
        model_supports_reasoning_summaries: Some(true),
        ..Default::default()
    };

    let updated = with_config_overrides(model.clone(), &config);
    let mut expected = model;
    expected.supports_reasoning_summaries = true;

    assert_eq!(updated, expected);
}

#[test]
fn reasoning_summaries_override_false_does_not_disable_support() {
    let mut model = model_info_from_slug("unknown-model");
    model.supports_reasoning_summaries = true;
    let config = ModelsManagerConfig {
        model_supports_reasoning_summaries: Some(false),
        ..Default::default()
    };

    let updated = with_config_overrides(model.clone(), &config);

    assert_eq!(updated, model);
}

#[test]
fn reasoning_summaries_override_false_is_noop_when_model_is_false() {
    let model = model_info_from_slug("unknown-model");
    let config = ModelsManagerConfig {
        model_supports_reasoning_summaries: Some(false),
        ..Default::default()
    };

    let updated = with_config_overrides(model.clone(), &config);

    assert_eq!(updated, model);
}

/// The global `model_context_window` override is a legacy knob with no paired
/// max of its own, so it keeps its historical clamp. Per-model
/// `model_options.context_window` is validated at config load instead and must
/// never be clamped here — see
/// `per_model_context_window_override_is_applied_verbatim`.
#[test]
fn global_model_context_window_override_clamps_to_max_context_window() {
    let mut model = model_info_from_slug("unknown-model");
    model.context_window = Some(273_000);
    model.max_context_window = Some(400_000);
    let config = ModelsManagerConfig {
        model_context_window: Some(500_000),
        ..Default::default()
    };

    let updated = with_config_overrides(model.clone(), &config);
    let mut expected = model;
    expected.context_window = Some(400_000);

    assert_eq!(updated, expected);
}

#[test]
fn per_model_context_window_override_is_applied_verbatim() {
    let mut model = model_info_from_slug("unknown-model");
    model.context_window = Some(273_000);
    model.max_context_window = Some(400_000);
    let config = ModelsManagerConfig {
        model_metadata_overrides: vec![model_service_api::ModelMetadataOverride {
            model: "unknown-model".to_string(),
            provider: None,
            context_window: Some(500_000),
            max_context_window: Some(400_000),
            auto_compact_token_limit: None,
            auto_compact_byte_limit: None,
            max_request_bytes: None,
        }],
        ..Default::default()
    };

    let updated = with_config_overrides(model, &config);

    // Not reduced to 400_000: an over-limit value is a config-load error, so by
    // the time it reaches this layer it is already known to be valid.
    assert_eq!(updated.context_window, Some(500_000));
    assert_eq!(updated.max_context_window, Some(400_000));
}

#[test]
fn model_context_window_uses_model_value_without_override() {
    let mut model = model_info_from_slug("unknown-model");
    model.context_window = Some(273_000);
    model.max_context_window = Some(400_000);
    let config = ModelsManagerConfig::default();

    let updated = with_config_overrides(model.clone(), &config);

    assert_eq!(updated, model);
}

/// Artifact publishing is a client-provided dynamic tool now, so the server
/// prompt must not advertise a tool it no longer serves.
#[test]
fn base_instructions_do_not_advertise_the_removed_artifact_tool() {
    let model = model_info_from_slug("unknown-model");

    assert!(!BASE_INSTRUCTIONS.contains("# Artifact Publishing"));
    assert!(!model.base_instructions.contains("# Artifact Publishing"));
    assert!(!BASE_INSTRUCTIONS.contains(LEGACY_ARTIFACT_TOKEN));
}

#[test]
fn bundled_catalog_models_do_not_advertise_the_removed_artifact_tool_after_resolution() {
    let models_response = bundled_models_response().expect("bundled models should parse");
    let candidate = models_response
        .models
        .iter()
        .find(|model| model.slug == "gpt-5.4")
        .cloned()
        .expect("catalog slug should exist");

    let model = construct_model_info_from_candidates(
        "gpt-5.4",
        &[candidate],
        &ModelsManagerConfig::default(),
    );

    assert!(!model.base_instructions.contains("# Artifact Publishing"));
    assert!(
        !model
            .get_model_instructions(None)
            .contains("# Artifact Publishing")
    );
}

#[test]
fn config_base_instructions_override_does_not_inject_artifact_guidance() {
    let model = model_info_from_slug("unknown-model");
    let config = ModelsManagerConfig {
        base_instructions: Some("custom instructions".to_string()),
        ..Default::default()
    };

    let updated = with_config_overrides(model, &config);

    assert!(updated.base_instructions.starts_with("custom instructions"));
    assert!(!updated.base_instructions.contains("# Artifact Publishing"));
    assert!(!updated.base_instructions.contains(LEGACY_ARTIFACT_TOKEN));
}
