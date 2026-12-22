use app_server_protocol::Model;
use app_server_protocol::ModelServiceTier;
use app_server_protocol::ModelUpgradeInfo;
use app_server_protocol::ReasoningEffortOption;
use auth_types::RequestAuthSnapshot;
use model_service::model_info;
use model_service_api::ModelCatalogRefresh;
use model_service_api::ModelProviderInfo;
use protocol::openai_models::ModelPreset;
use protocol::openai_models::ReasoningEffort;
use protocol::openai_models::ReasoningEffortPreset;
use thread_service::ThreadService;
use thread_service::config::Config;

const OPENAI_PROVIDER_ID: &str = "openai";
const AMAZON_BEDROCK_PROVIDER_ID: &str = "amazon-bedrock";

pub(crate) async fn supported_models(
    thread_service: &ThreadService,
    config: &Config,
    include_hidden: bool,
) -> Vec<Model> {
    supported_models_with_refresh(
        thread_service,
        config,
        include_hidden,
        ModelCatalogRefresh::OnlineIfUncached,
    )
    .await
}

/// Same per-provider catalog as [`supported_models`], with an explicit refresh
/// policy. Read-only projections (e.g. the config workspace) pass `Offline` so
/// they serve the existing cache without ever starting a network fetch.
pub(crate) async fn supported_models_with_refresh(
    thread_service: &ThreadService,
    config: &Config,
    include_hidden: bool,
    refresh: ModelCatalogRefresh,
) -> Vec<Model> {
    let mut model_provider_ids = config.model_providers.keys().collect::<Vec<_>>();
    model_provider_ids
        .sort_by(|left, right| provider_sort_key(left).cmp(&provider_sort_key(right)));
    let openai_authenticated = thread_service
        .auth_runtime()
        .auth_cached()
        .as_ref()
        .is_some_and(RequestAuthSnapshot::is_chatgpt_auth);

    let mut models = Vec::new();
    for model_provider_id in model_provider_ids {
        let Some(provider_info) = config.model_providers.get(model_provider_id) else {
            continue;
        };
        if model_provider_id == OPENAI_PROVIDER_ID
            && !should_list_openai_catalog(provider_info, openai_authenticated)
        {
            continue;
        }
        if model_provider_id == AMAZON_BEDROCK_PROVIDER_ID
            && !should_list_bedrock_catalog(
                provider_info
                    .aws
                    .as_ref()
                    .and_then(|aws| aws.profile.as_deref()),
                provider_info
                    .aws
                    .as_ref()
                    .and_then(|aws| aws.region.as_deref()),
            )
        {
            continue;
        }
        let model_catalog = if model_provider_id == &config.model_provider_id {
            config.model_catalog.clone()
        } else {
            None
        };
        models.extend(
            thread_service
                .list_models_for_provider(
                    config,
                    model_provider_id,
                    provider_info.clone(),
                    model_catalog,
                    refresh,
                )
                .await
                .into_iter()
                .filter(|preset| include_hidden || preset.show_in_picker)
                .map(|preset| model_from_preset(preset, model_provider_id)),
        );
    }
    models
}

/// Add the active and per-option configured models.
///
/// Returns a typed error when a configured `context_window` exceeds the limit
/// that actually applies to that model — the catalog's limit already on the
/// entry. The per-model `max_context_window` TOML override was removed, so this
/// is the only place the catalog limit and the configured window meet.
pub(crate) fn add_configured_model(
    models: &mut Vec<Model>,
    config: &Config,
) -> Result<(), String> {
    if let Some(model) = config.model.as_deref() {
        add_active_configured_model(models, config, model);
    }
    add_configured_model_options(models, config);
    validate_configured_context_windows(models, &config.model_options)
}

/// Check every configured option against the limit now on its model entry.
fn validate_configured_context_windows(
    models: &[Model],
    model_options: &[model_service_api::ModelOptionToml],
) -> Result<(), String> {
    for model_option in model_options {
        let Some(context_window) = model_option.context_window else {
            continue;
        };
        let Some(entry) = models.iter().find(|entry| {
            entry.model == model_option.model
                && entry.model_provider.as_deref() == Some(model_option.provider.as_str())
        }) else {
            continue;
        };
        if let Err(exceeded) = model_service_api::validate_configured_context_window_against_max(
            Some(context_window),
            entry.max_context_window,
        ) {
            return Err(format!(
                "model_options.{}/{}: context_window {} exceeds max_context_window {}",
                model_option.provider,
                model_option.model,
                exceeded.context_window,
                exceeded.max_context_window
            ));
        }
    }
    Ok(())
}

fn add_active_configured_model(models: &mut Vec<Model>, config: &Config, model: &str) {
    let provider_name = configured_provider_name(&config.model_provider.name);
    if let Some(model_option) = config.model_options.iter().find(|model_option| {
        model_option.provider == config.model_provider_id && model_option.model == model
    }) {
        let option = ConfiguredModelOptionView {
            provider_id: &model_option.provider,
            model: &model_option.model,
            context_window: model_option.context_window,
        };
        let description = configured_model_description(provider_name.as_deref());
        upsert_configured_model_option(
            models,
            option,
            config.model_reasoning_effort.clone(),
            description,
        );
        return;
    }

    if let Some(existing) = models.iter_mut().find(|entry| {
        (entry.model == model || entry.id == model)
            && entry.model_provider.as_deref() == Some(config.model_provider_id.as_str())
    }) {
        if let Some(provider_name) = provider_name {
            existing.description = format!("{} · 当前配置: {provider_name}", existing.description);
        }
        existing.model_provider = Some(config.model_provider_id.clone());
        return;
    }

    models.push(configured_model(
        &config.model_provider_id,
        model,
        config.model_reasoning_effort.clone(),
        configured_model_description(provider_name.as_deref()),
    ));
}

fn add_configured_model_options(models: &mut Vec<Model>, config: &Config) {
    for model_option in &config.model_options {
        if !config.model_providers.contains_key(&model_option.provider) {
            continue;
        }
        let provider = config.model_providers.get(&model_option.provider);
        let provider_name = provider.and_then(|provider| configured_provider_name(&provider.name));
        let option = ConfiguredModelOptionView {
            provider_id: &model_option.provider,
            model: &model_option.model,
            context_window: model_option.context_window,
        };
        let description = configured_model_option_description(provider_name.as_deref());
        upsert_configured_model_option(
            models,
            option,
            config.model_reasoning_effort.clone(),
            description,
        );
    }
}

fn upsert_configured_model_option(
    models: &mut Vec<Model>,
    option: ConfiguredModelOptionView<'_>,
    model_reasoning_effort: Option<ReasoningEffort>,
    description: String,
) {
    if let Some(existing) = models.iter_mut().find(|entry| {
        entry.model == option.model
            && entry.model_provider.as_deref() == Some(option.provider_id)
    }) {
        apply_configured_model_option_overrides(existing, option, description);
    } else {
        models.push(configured_model_from_option(
            option,
            model_reasoning_effort,
            description,
        ));
    }
}

fn apply_configured_model_option_overrides(
    model: &mut Model,
    model_option: ConfiguredModelOptionView<'_>,
    description: String,
) {
    model.id = configured_model_id(model_option.provider_id, model_option.model);
    model.description = description;
    if let Some(context_window) = model_option.context_window {
        // Verbatim: an over-limit value is rejected by config validation, never
        // silently reduced to `max_context_window`.
        model.context_window = Some(context_window);
    }
}

fn configured_model_from_option(
    model_option: ConfiguredModelOptionView<'_>,
    model_reasoning_effort: Option<ReasoningEffort>,
    description: String,
) -> Model {
    let mut model_info = model_info::model_info_from_slug(model_option.model);
    model_info.visibility = protocol::openai_models::ModelVisibility::List;
    // The model is absent from the provider catalog, so the slug's fallback
    // metadata carries a placeholder limit (272K), not this model's real limit.
    // An unknown limit must stay unknown so it never rejects a legitimate
    // `context_window`.
    model_info.max_context_window = None;
    if let Some(context_window) = model_option.context_window {
        // Verbatim; see `apply_configured_model_option_overrides`.
        model_info.context_window = Some(context_window);
    }
    if let Some(reasoning_effort) = model_reasoning_effort {
        model_info.default_reasoning_level = Some(reasoning_effort);
    }
    configured_model_from_preset(model_option.provider_id, model_info.into(), description)
}

struct ConfiguredModelOptionView<'a> {
    provider_id: &'a str,
    model: &'a str,
    context_window: Option<i64>,
}

fn configured_model_from_preset(
    provider_id: &str,
    preset: ModelPreset,
    description: String,
) -> Model {
    Model {
        id: configured_model_id(provider_id, &preset.model),
        description,
        model_provider: Some(provider_id.to_string()),
        ..model_from_preset(preset, provider_id)
    }
}

fn configured_model(
    provider_id: &str,
    model: &str,
    model_reasoning_effort: Option<ReasoningEffort>,
    description: String,
) -> Model {
    let default_reasoning_effort = model_reasoning_effort.unwrap_or(ReasoningEffort::MEDIUM);
    Model {
        id: configured_model_id(provider_id, model),
        model: model.to_string(),
        model_provider: Some(provider_id.to_string()),
        upgrade: None,
        upgrade_info: None,
        availability_nux: None,
        display_name: model.to_string(),
        description,
        hidden: false,
        supported_reasoning_efforts: vec![ReasoningEffortOption {
            reasoning_effort: default_reasoning_effort.clone(),
            description: "当前配置的默认 reasoning".to_string(),
        }],
        default_reasoning_effort,
        input_modalities: protocol::openai_models::default_input_modalities(),
        context_window: None,
        max_context_window: None,
        supports_personality: false,
        additional_speed_tiers: Vec::new(),
        service_tiers: Vec::new(),
        is_default: false,
    }
}

fn configured_provider_name(provider_name: &str) -> Option<String> {
    if provider_name.is_empty() {
        None
    } else {
        Some(provider_name.to_string())
    }
}

fn configured_model_id(provider_id: &str, model: &str) -> String {
    format!("configured:{provider_id}:{model}")
}

fn catalog_model_id(provider_id: &str, id: &str) -> String {
    if provider_id == OPENAI_PROVIDER_ID {
        id.to_string()
    } else {
        format!("provider:{provider_id}:{id}")
    }
}

fn provider_sort_key(provider_id: &str) -> (u8, &str) {
    match provider_id {
        OPENAI_PROVIDER_ID => (0, provider_id),
        AMAZON_BEDROCK_PROVIDER_ID => (1, provider_id),
        _ => (2, provider_id),
    }
}

fn should_list_bedrock_catalog(profile: Option<&str>, region: Option<&str>) -> bool {
    let has_bearer_token = std::env::var("AWS_BEARER_TOKEN_BEDROCK")
        .ok()
        .is_some_and(|value| !value.trim().is_empty());
    let has_configured_aws_profile = profile.is_some_and(|profile| !profile.trim().is_empty());
    let has_configured_bearer_region =
        region.is_some_and(|region| !region.trim().is_empty()) && has_bearer_token;

    has_configured_aws_profile || has_configured_bearer_region
}

/// The built-in OpenAI catalog is useful only when the user has a way to reach
/// it: a ChatGPT login, or an explicitly configured bearer/env credential on
/// the provider. An unauthenticated cloud sandbox still receives the built-in
/// `openai` provider from config defaults, but should not show that empty group
/// in the model picker.
fn should_list_openai_catalog(
    provider: &ModelProviderInfo,
    chatgpt_authenticated: bool,
) -> bool {
    let has_env_key = provider
        .env_key
        .as_deref()
        .is_some_and(|env_key| !env_key.trim().is_empty());
    let has_bearer_token = provider
        .experimental_bearer_token
        .as_deref()
        .is_some_and(|token| !token.trim().is_empty());
    chatgpt_authenticated || has_env_key || has_bearer_token
}

fn configured_model_description(provider_name: Option<&str>) -> String {
    match provider_name {
        Some(provider_name) => format!("当前配置中的模型 · {provider_name}"),
        None => "当前配置中的模型".to_string(),
    }
}

fn configured_model_option_description(provider_name: Option<&str>) -> String {
    match provider_name {
        Some(provider_name) => format!("配置文件中的模型 · {provider_name}"),
        None => "配置文件中的模型".to_string(),
    }
}

fn model_from_preset(preset: ModelPreset, model_provider_id: &str) -> Model {
    Model {
        id: catalog_model_id(model_provider_id, &preset.id),
        model: preset.model.to_string(),
        model_provider: Some(model_provider_id.to_string()),
        upgrade: preset.upgrade.as_ref().map(|upgrade| upgrade.id.clone()),
        upgrade_info: preset.upgrade.as_ref().map(|upgrade| ModelUpgradeInfo {
            model: upgrade.id.clone(),
            upgrade_copy: upgrade.upgrade_copy.clone(),
            model_link: upgrade.model_link.clone(),
            migration_markdown: upgrade.migration_markdown.clone(),
        }),
        availability_nux: preset.availability_nux.map(Into::into),
        display_name: preset.display_name.to_string(),
        description: preset.description.to_string(),
        hidden: !preset.show_in_picker,
        supported_reasoning_efforts: reasoning_efforts_from_preset(
            preset.supported_reasoning_efforts,
        ),
        default_reasoning_effort: preset.default_reasoning_effort.clone(),
        input_modalities: preset.input_modalities,
        context_window: preset.context_window,
        max_context_window: preset.max_context_window,
        supports_personality: preset.supports_personality,
        additional_speed_tiers: preset.additional_speed_tiers,
        service_tiers: preset
            .service_tiers
            .into_iter()
            .map(|service_tier| ModelServiceTier {
                id: service_tier.id,
                name: service_tier.name,
                description: service_tier.description,
            })
            .collect(),
        is_default: preset.is_default,
    }
}

fn reasoning_efforts_from_preset(
    efforts: Vec<ReasoningEffortPreset>,
) -> Vec<ReasoningEffortOption> {
    efforts
        .iter()
        .map(|preset| ReasoningEffortOption {
            reasoning_effort: preset.effort.clone(),
            description: preset.description.to_string(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A configured context window above the model's max is a config-load
    /// error; this layer must pass the value through unchanged rather than
    /// quietly shrinking it, or the user would never see which value was wrong.
    #[test]
    fn configured_option_keeps_context_window_verbatim() {
        let mut model = configured_model(
            "deepseek",
            "deepseek-flash",
            None,
            "configured".to_string(),
        );
        model.max_context_window = Some(1_048_576);

        apply_configured_model_option_overrides(
            &mut model,
            ConfiguredModelOptionView {
                provider_id: "deepseek",
                model: "deepseek-flash",
                context_window: Some(2_000_000),
            },
            "configured".to_string(),
        );

        assert_eq!(model.context_window, Some(2_000_000));
        // The catalog max is untouched; only `context_window` is overridden.
        assert_eq!(model.max_context_window, Some(1_048_576));
    }

    /// The common case: the user writes only `context_window`; the limit comes
    /// from the provider catalog. An over-limit value must be rejected, and the
    /// message must carry both numbers.
    #[test]
    fn configured_option_above_catalog_limit_is_rejected() {
        let model = configured_model_with_max("deepseek", "deepseek-flash", 1_048_576);
        let error = validate_configured_context_windows(
            std::slice::from_ref(&model),
            &[model_option("deepseek", "deepseek-flash", Some(2_000_000))],
        )
        .expect_err("an over-limit context window must be rejected");

        assert!(
            error.contains("context_window 2000000 exceeds max_context_window 1048576"),
            "unexpected error: {error}"
        );
    }

    /// Within the limit (or with no configured window) stays accepted.
    #[test]
    fn configured_option_within_limit_is_accepted() {
        for context_window in [Some(1_048_576_i64), Some(500_000), None] {
            let mut model = configured_model_with_max("deepseek", "deepseek-flash", 1_048_576);
            apply_configured_model_option_overrides(
                &mut model,
                ConfiguredModelOptionView {
                    provider_id: "deepseek",
                    model: "deepseek-flash",
                    context_window,
                },
                "configured".to_string(),
            );

            validate_configured_context_windows(
                std::slice::from_ref(&model),
                &[model_option("deepseek", "deepseek-flash", context_window)],
            )
            .unwrap_or_else(|error| {
                panic!("context_window={context_window:?} should pass: {error}")
            });
        }
    }

    /// A configured model entry whose limit came from the catalog.
    fn configured_model_with_max(provider: &str, model: &str, max: i64) -> Model {
        let mut entry = configured_model(provider, model, None, "configured".to_string());
        entry.max_context_window = Some(max);
        entry
    }

    fn model_option(
        provider: &str,
        model: &str,
        context_window: Option<i64>,
    ) -> model_service_api::ModelOptionToml {
        model_service_api::ModelOptionToml {
            model: model.to_string(),
            provider: provider.to_string(),
            context_window,
            ..Default::default()
        }
    }

    /// A model the provider catalog does not know has no authoritative limit:
    /// the fallback metadata's placeholder 272K must not become the limit, or a
    /// legitimate `context_window` on a catalog-less provider (`ark`,
    /// `modelhub`) would be rejected and the model list would fail to load.
    #[test]
    fn configured_model_from_option_keeps_context_window_and_unknown_limit() {
        let model = configured_model_from_option(
            ConfiguredModelOptionView {
                provider_id: "ark",
                model: "ark-unknown",
                context_window: Some(500_000),
            },
            None,
            "configured".to_string(),
        );

        assert_eq!(model.context_window, Some(500_000));
        assert_eq!(
            model.max_context_window, None,
            "the fallback 272K placeholder must not be reported as the real limit"
        );

        validate_configured_context_windows(
            std::slice::from_ref(&model),
            &[model_option("ark", "ark-unknown", Some(500_000))],
        )
        .expect("an unknown limit must not reject a configured window");
    }

    #[test]
    fn configured_option_preserves_provider_catalog_reasoning_metadata() {
        let mut model = Model {
            id: "provider:deepseek:deepseek-flash".to_string(),
            model: "deepseek-flash".to_string(),
            model_provider: Some("deepseek".to_string()),
            upgrade: None,
            upgrade_info: None,
            availability_nux: None,
            display_name: "DeepSeek Flash".to_string(),
            description: "provider catalog".to_string(),
            hidden: false,
            supported_reasoning_efforts: vec![
                ReasoningEffortOption {
                    reasoning_effort: ReasoningEffort::LOW,
                    description: "low".to_string(),
                },
                ReasoningEffortOption {
                    reasoning_effort: ReasoningEffort::HIGH,
                    description: "high".to_string(),
                },
                ReasoningEffortOption {
                    reasoning_effort: ReasoningEffort::MAX,
                    description: "max".to_string(),
                },
            ],
            default_reasoning_effort: ReasoningEffort::HIGH,
            input_modalities: protocol::openai_models::default_input_modalities(),
            context_window: Some(1_048_576),
            max_context_window: Some(1_048_576),
            supports_personality: false,
            additional_speed_tiers: Vec::new(),
            service_tiers: Vec::new(),
            is_default: false,
        };
        let reasoning = model.supported_reasoning_efforts.clone();

        apply_configured_model_option_overrides(
            &mut model,
            ConfiguredModelOptionView {
                provider_id: "deepseek",
                model: "deepseek-flash",
                context_window: Some(1_048_576),
            },
            "配置文件中的模型 · DeepSeek".to_string(),
        );

        assert_eq!(model.id, "configured:deepseek:deepseek-flash");
        assert_eq!(model.supported_reasoning_efforts, reasoning);
        assert_eq!(model.default_reasoning_effort, ReasoningEffort::HIGH);
        assert_eq!(model.context_window, Some(1_048_576));
        assert_eq!(model.max_context_window, Some(1_048_576));
    }

    #[test]
    fn openai_catalog_visibility_requires_chatgpt_or_provider_credentials() {
        let built_in = ModelProviderInfo::create_openai_provider(/*base_url*/ None);
        assert!(!should_list_openai_catalog(&built_in, false));
        assert!(should_list_openai_catalog(&built_in, true));

        let mut with_env_key = built_in.clone();
        with_env_key.env_key = Some("OPENAI_API_KEY".to_string());
        assert!(should_list_openai_catalog(&with_env_key, false));

        let mut with_blank_env_key = built_in.clone();
        with_blank_env_key.env_key = Some("   ".to_string());
        assert!(!should_list_openai_catalog(&with_blank_env_key, false));

        let mut with_bearer = built_in.clone();
        with_bearer.experimental_bearer_token = Some("sk-test".to_string());
        assert!(should_list_openai_catalog(&with_bearer, false));

        let mut with_blank_bearer = built_in;
        with_blank_bearer.experimental_bearer_token = Some("  ".to_string());
        assert!(!should_list_openai_catalog(&with_blank_bearer, false));
    }
}
