use super::*;
use crate::JsonSchema;
use crate::ResponsesApiNamespace;
use crate::ResponsesApiTool;
use features::Feature;
use features::Features;
use model_service_api::HostedWebSearchCapability;
use model_service_api::ProviderCapabilities;
use model_service_api::WebSearchContentCapability;
use pretty_assertions::assert_eq;
use protocol::config_types::WebSearchMode;
use protocol::config_types::WindowsSandboxLevel;
use protocol::models::PermissionProfile;
use protocol::openai_models::ModelInfo;
use protocol::openai_models::WebSearchToolType;
use protocol::protocol::SessionSource;
use serde_json::json;
use std::collections::BTreeMap;
use tool_config::ToolsConfigParams;

#[test]
fn hosted_model_tool_specs_exclude_native_image_generation() {
    let mut features = Features::with_defaults();
    features.enable(Feature::ImageGeneration);
    let model_info = model_info();
    let available_models = Vec::new();
    let config = ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &features,
        provider_capabilities: ProviderCapabilities::default(),
        image_generation_available: false,
        web_search_mode: Some(WebSearchMode::Live),
        web_search_mode_explicitly_configured: false,
        session_source: SessionSource::Cli,
        permission_profile: &PermissionProfile::Disabled,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    });

    assert_eq!(
        hosted_model_tool_specs(&config),
        vec![ToolSpec::WebSearch {
            external_web_access: Some(true),
            filters: None,
            user_location: None,
            search_context_size: None,
            search_content_types: None,
        }]
    );
}

#[test]
fn unavailable_image_generation_does_not_remove_hosted_web_search() {
    let mut features = Features::with_defaults();
    features.enable(Feature::ImageGeneration);
    let model_info = model_info();
    let available_models = Vec::new();
    let config = ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &features,
        provider_capabilities: ProviderCapabilities {
            image_generation: false,
            ..ProviderCapabilities::default()
        },
        image_generation_available: false,
        web_search_mode: Some(WebSearchMode::Live),
        web_search_mode_explicitly_configured: false,
        session_source: SessionSource::Cli,
        permission_profile: &PermissionProfile::Disabled,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    });

    assert_eq!(
        hosted_model_tool_specs(&config),
        vec![ToolSpec::WebSearch {
            external_web_access: Some(true),
            filters: None,
            user_location: None,
            search_context_size: None,
            search_content_types: None,
        }]
    );
}

#[test]
fn text_only_provider_clamps_text_and_image_model_search() {
    let config = web_search_tools_config(
        WebSearchToolType::TextAndImage,
        WebSearchContentCapability::Text,
        Some(WebSearchMode::Live),
    );

    assert_eq!(
        hosted_model_tool_specs(&config),
        vec![ToolSpec::WebSearch {
            external_web_access: Some(true),
            filters: None,
            user_location: None,
            search_context_size: None,
            search_content_types: None,
        }]
    );
}

#[test]
fn image_capable_provider_preserves_text_and_image_model_search() {
    let config = web_search_tools_config(
        WebSearchToolType::TextAndImage,
        WebSearchContentCapability::TextAndImage,
        Some(WebSearchMode::Live),
    );

    assert_eq!(
        hosted_model_tool_specs(&config),
        vec![ToolSpec::WebSearch {
            external_web_access: Some(true),
            filters: None,
            user_location: None,
            search_context_size: None,
            search_content_types: Some(vec!["text".to_string(), "image".to_string()]),
        }]
    );
}

#[test]
fn text_model_search_stays_text_only_for_image_capable_provider() {
    let config = web_search_tools_config(
        WebSearchToolType::Text,
        WebSearchContentCapability::TextAndImage,
        Some(WebSearchMode::Live),
    );

    assert_eq!(
        hosted_model_tool_specs(&config),
        vec![ToolSpec::WebSearch {
            external_web_access: Some(true),
            filters: None,
            user_location: None,
            search_context_size: None,
            search_content_types: None,
        }]
    );
}

#[test]
fn disabled_provider_or_mode_omits_hosted_web_search() {
    let provider_disabled = web_search_tools_config(
        WebSearchToolType::TextAndImage,
        WebSearchContentCapability::Disabled,
        Some(WebSearchMode::Live),
    );
    let mode_disabled = web_search_tools_config(
        WebSearchToolType::TextAndImage,
        WebSearchContentCapability::TextAndImage,
        Some(WebSearchMode::Disabled),
    );

    assert!(hosted_model_tool_specs(&provider_disabled).is_empty());
    assert!(hosted_model_tool_specs(&mode_disabled).is_empty());
}

#[test]
fn unavailable_hosted_web_search_does_not_remove_non_hosted_search_tool() {
    let mut features = Features::with_defaults();
    features.enable(Feature::ImageGeneration);
    features.enable(Feature::ToolSearch);
    let mut model_info = model_info();
    model_info.supports_search_tool = true;
    let available_models = Vec::new();
    let config = ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &features,
        provider_capabilities: ProviderCapabilities {
            hosted_web_search: HostedWebSearchCapability::Unavailable,
            web_search_content: WebSearchContentCapability::Text,
            ..ProviderCapabilities::default()
        },
        image_generation_available: false,
        web_search_mode: Some(WebSearchMode::Live),
        web_search_mode_explicitly_configured: false,
        session_source: SessionSource::Cli,
        permission_profile: &PermissionProfile::Disabled,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    });

    assert!(hosted_model_tool_specs(&config).is_empty());
    assert_eq!(config.unsupported_hosted_web_search_mode, None);
}

#[test]
fn explicit_unavailable_hosted_web_search_is_recorded_for_local_rejection() {
    let model_info = model_info();
    let available_models = Vec::new();
    let config = ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &Features::with_defaults(),
        provider_capabilities: ProviderCapabilities {
            hosted_web_search: HostedWebSearchCapability::Unavailable,
            web_search_content: WebSearchContentCapability::Text,
            ..ProviderCapabilities::default()
        },
        image_generation_available: false,
        web_search_mode: Some(WebSearchMode::Live),
        web_search_mode_explicitly_configured: true,
        session_source: SessionSource::Cli,
        permission_profile: &PermissionProfile::Disabled,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    });

    assert!(hosted_model_tool_specs(&config).is_empty());
    assert_eq!(
        config.unsupported_hosted_web_search_mode,
        Some(WebSearchMode::Live)
    );
}

#[test]
fn merge_tool_specs_into_namespaces_merges_sorts_and_fills_description() {
    assert_eq!(
        merge_tool_specs_into_namespaces(vec![
            namespace_spec("test_server/", "", vec![function_tool("zebra", "z")]),
            ToolSpec::Function(function_tool("plain", "Plain tool")),
            namespace_spec(
                "test_server/",
                "Test server tools.",
                vec![function_tool("alpha", "a")]
            ),
            namespace_spec("empty_server/", "", vec![function_tool("echo", "Echo")]),
        ]),
        vec![
            namespace_spec(
                "test_server/",
                "Test server tools.",
                vec![function_tool("alpha", "a"), function_tool("zebra", "z")]
            ),
            ToolSpec::Function(function_tool("plain", "Plain tool")),
            namespace_spec(
                "empty_server/",
                "Tools in the empty_server/ namespace.",
                vec![function_tool("echo", "Echo")]
            ),
        ]
    );
}

#[test]
fn code_mode_exec_plan_sorts_namespaced_tools_after_plain_tools() {
    let specs = vec![
        namespace_spec(
            "beta_",
            "Beta tools",
            vec![
                function_tool("zulu", "Zulu"),
                function_tool("alpha", "Alpha"),
            ],
        ),
        ToolSpec::Function(function_tool("plain", "Plain tool")),
        namespace_spec("alpha_", "Alpha tools", vec![function_tool("echo", "Echo")]),
    ];

    let plan = code_mode_exec_plan_for_specs(&specs);

    assert_eq!(
        plan.enabled_tools
            .iter()
            .map(|tool| tool.name.as_str())
            .collect::<Vec<_>>(),
        vec!["plain", "alpha_echo", "beta_alpha", "beta_zulu"]
    );
    assert_eq!(
        plan.namespace_descriptions
            .get("alpha_")
            .expect("alpha namespace description")
            .description,
        "Alpha tools"
    );
}

fn function_tool(name: &str, description: &str) -> ResponsesApiTool {
    ResponsesApiTool {
        name: name.to_string(),
        description: description.to_string(),
        strict: false,
        defer_loading: None,
        parameters: JsonSchema::object(
            BTreeMap::new(),
            /*required*/ None,
            /*additional_properties*/ None,
        ),
        output_schema: None,
    }
}

fn namespace_spec(name: &str, description: &str, tools: Vec<ResponsesApiTool>) -> ToolSpec {
    ToolSpec::Namespace(ResponsesApiNamespace {
        name: name.to_string(),
        description: description.to_string(),
        tools: tools
            .into_iter()
            .map(ResponsesApiNamespaceTool::Function)
            .collect(),
    })
}

fn web_search_tools_config(
    model_preference: WebSearchToolType,
    provider_capability: WebSearchContentCapability,
    web_search_mode: Option<WebSearchMode>,
) -> ToolsConfig {
    let features = Features::with_defaults();
    let mut model_info = model_info();
    model_info.web_search_tool_type = model_preference;
    let available_models = Vec::new();
    ToolsConfig::new(&ToolsConfigParams {
        model_info: &model_info,
        available_models: &available_models,
        features: &features,
        provider_capabilities: ProviderCapabilities {
            web_search_content: provider_capability,
            ..ProviderCapabilities::default()
        },
        image_generation_available: false,
        web_search_mode,
        web_search_mode_explicitly_configured: false,
        session_source: SessionSource::Cli,
        permission_profile: &PermissionProfile::Disabled,
        windows_sandbox_level: WindowsSandboxLevel::Disabled,
    })
}

fn model_info() -> ModelInfo {
    serde_json::from_value(json!({
        "slug": "gpt-5-codex",
        "display_name": "GPT-5 Codex",
        "description": null,
        "supported_reasoning_levels": [],
        "shell_type": "shell_command",
        "visibility": "list",
        "supported_in_api": true,
        "priority": 1,
        "availability_nux": null,
        "upgrade": null,
        "base_instructions": "base",
        "model_messages": null,
        "supports_reasoning_summaries": false,
        "default_reasoning_summary": "auto",
        "support_verbosity": false,
        "default_verbosity": null,
        "apply_patch_tool_type": "freeform",
        "truncation_policy": {
            "mode": "bytes",
            "limit": 10000
        },
        "supports_parallel_tool_calls": false,
        "supports_image_detail_original": false,
        "context_window": null,
        "experimental_supported_tools": [],
        "input_modalities": ["text", "image"],
        "supports_search_tool": false
    }))
    .expect("deserialize test model")
}
