use crate::role_config::AGENT_TYPE_UNAVAILABLE_ERROR;
use crate::apply_role_to_config;
use crate::load_agent_role_layer;
use agent_roles::AgentCapabilityAllowlist;
use agent_roles::AgentRoleConfig;
use config_types::ConfigLayerSource;
use config_service::CONFIG_TOML_FILE;
use config_service::Config;
use config_service::ConfigBuilder;
use config_service::ConfigLayerStackOrdering;
use config_service::ConfigOverrides;
use pretty_assertions::assert_eq;
use protocol::config_types::ReasoningSummary;
use protocol::config_types::Verbosity;
use protocol::openai_models::ReasoningEffort;
use std::path::PathBuf;
use tempfile::TempDir;
use toml::Value as TomlValue;

async fn test_config_with_cli_overrides(
    cli_overrides: Vec<(String, TomlValue)>,
) -> (TempDir, Config) {
    let home = TempDir::new().expect("create temp dir");
    let home_path = home.path().to_path_buf();
    let config = ConfigBuilder::default()
        .codex_home(home_path.clone())
        .cli_overrides(cli_overrides)
        .fallback_cwd(Some(home_path))
        .build()
        .await
        .expect("load test config");
    (home, config)
}

async fn write_role_config(home: &TempDir, name: &str, contents: &str) -> PathBuf {
    let role_path = home.path().join(name);
    tokio::fs::write(&role_path, contents)
        .await
        .expect("write role config");
    role_path
}

fn session_flags_layer_count(config: &Config) -> usize {
    config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .filter(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .count()
}

#[tokio::test]
async fn role_derived_layers_do_not_relabel_explicit_caller_origin() {
    let (home, mut config) = test_config_with_cli_overrides(vec![
        ("skills.include_instructions".into(), TomlValue::Boolean(false)),
        ("features.tool_search".into(), TomlValue::Boolean(false)),
    ]).await;
    let path = write_role_config(&home, "origin-role.toml",
        "developer_instructions = \"role origin fixture\"").await;
    config.agent_roles.insert("origin-role".into(), AgentRoleConfig {
        config_file: Some(path),
        ..Default::default()
    });
    let callers = config.config_layer_stack.get_layers(
        ConfigLayerStackOrdering::LowestPrecedenceFirst, true,
    ).into_iter().filter(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .cloned().collect::<Vec<_>>();
    assert!(!callers.is_empty());
    assert!(callers.iter().all(|layer| !layer.is_role_derived()));
    apply_role_to_config(&mut config, Some("origin-role")).await.unwrap();
    let layers = config.config_layer_stack.get_layers(
        ConfigLayerStackOrdering::LowestPrecedenceFirst, true,
    );
    let retained = layers.iter().copied()
        .filter(|layer| layer.name == ConfigLayerSource::SessionFlags && !layer.is_role_derived())
        .cloned().collect::<Vec<_>>();
    assert_eq!(retained, callers);
    assert!(layers.iter().any(|layer| layer.is_role_derived()));
    assert!(!config.include_skill_instructions);
    assert_eq!(config.config_layer_stack.effective_config()
        .get("features").and_then(|features| features.get("tool_search"))
        .and_then(TomlValue::as_bool), Some(false));
}

#[tokio::test]
async fn apply_role_defaults_to_default_and_leaves_config_unchanged() {
    let (_home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let before = config.clone();

    apply_role_to_config(&mut config, /*role_name*/ None)
        .await
        .expect("default role should apply");

    assert_eq!(before, config);
}

#[tokio::test]
async fn apply_role_returns_error_for_unknown_role() {
    let (_home, mut config) = test_config_with_cli_overrides(Vec::new()).await;

    let err = apply_role_to_config(&mut config, Some("missing-role"))
        .await
        .expect_err("unknown role should fail");

    assert_eq!(err, "unknown agent_type 'missing-role'");
}

#[tokio::test]
async fn role_layer_prefers_source_path_and_reloads_it_on_each_call() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let config_path = write_role_config(
        &home,
        "declared.toml",
        "developer_instructions = \"config file\"",
    )
    .await;
    let source_path = write_role_config(
        &home,
        "source.toml",
        "developer_instructions = \"first source\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            config_file: Some(config_path),
            source_path: Some(source_path.clone()),
            ..Default::default()
        },
    );

    let first = load_agent_role_layer(&config, "custom")
        .await
        .expect("source role should load")
        .expect("source role should have a layer");
    assert_eq!(first.developer_instructions(), Some("first source"));

    tokio::fs::write(source_path, "developer_instructions = \"second source\"")
        .await
        .expect("rewrite source role");
    let second = load_agent_role_layer(&config, "custom")
        .await
        .expect("updated source role should load")
        .expect("updated source role should have a layer");
    assert_eq!(second.developer_instructions(), Some("second source"));
}

#[tokio::test]
async fn apply_role_resolves_relative_paths_from_custom_role_parent() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_dir = home.path().join("roles").join("custom");
    tokio::fs::create_dir_all(&role_dir)
        .await
        .expect("create nested role directory");
    let role_path = role_dir.join("relative.toml");
    tokio::fs::write(
        &role_path,
        "developer_instructions = \"Stay focused\"\nmodel_instructions_file = \"prompt.md\"",
    )
    .await
    .expect("write nested role config");
    tokio::fs::write(role_dir.join("prompt.md"), "Role model instructions")
        .await
        .expect("write role model instructions");
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            config_file: Some(role_path),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    let role_layer = config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .filter(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .last()
        .expect("role session layer");
    assert_eq!(
        role_layer.config.get("model_instructions_file"),
        Some(&TomlValue::String(
            role_dir.join("prompt.md").to_string_lossy().into_owned()
        ))
    );
}

#[tokio::test]
async fn apply_role_rejects_worker_and_explorer_without_external_definitions() {
    let (_home, mut config) = test_config_with_cli_overrides(Vec::new()).await;

    for role_name in ["worker", "explorer"] {
        let err = apply_role_to_config(&mut config, Some(role_name))
            .await
            .expect_err("removed built-in role should fail without an external definition");

        assert_eq!(err, format!("unknown agent_type '{role_name}'"));
    }
}

#[tokio::test]
async fn apply_external_explorer_role_uses_external_config() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_path = write_role_config(
        &home,
        "explorer.toml",
        "model = \"gpt-5.4-mini\"\nmodel_reasoning_effort = \"medium\"\n",
    )
    .await;
    config.agent_roles.insert(
        "explorer".to_string(),
        AgentRoleConfig {
            description: Some("External explorer.".to_string()),
            config_file: Some(role_path),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("explorer"))
        .await
        .expect("external explorer role should apply");

    assert_eq!(config.model.as_deref(), Some("gpt-5.4-mini"));
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::MEDIUM));
}

#[tokio::test]
async fn apply_external_worker_role_uses_external_markdown_definition() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_path = write_role_config(
        &home,
        "worker.md",
        r#"---
name: worker
description: External worker.
model: worker-model
---

Follow the externally configured worker instructions.
"#,
    )
    .await;
    config.agent_roles.insert(
        "worker".to_string(),
        AgentRoleConfig {
            description: Some("External worker.".to_string()),
            config_file: Some(role_path),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("worker"))
        .await
        .expect("external worker role should apply");

    assert_eq!(config.model.as_deref(), Some("worker-model"));
    assert_eq!(
        config.developer_instructions.as_deref(),
        Some("Follow the externally configured worker instructions.")
    );
}

#[tokio::test]
async fn markdown_inherit_preserves_effective_parent_model_provider_and_profile() {
    for (provider_id, endpoint, effective_model) in [
        (
            "ark",
            "https://ark-cn-beijing.bytedance.net/api/v3",
            "ep-parent",
        ),
        (
            "custom",
            "https://example.invalid/v1",
            "explicit-spawn-model",
        ),
    ] {
        let home = TempDir::new().expect("create temp dir");
        tokio::fs::write(home.path().join(CONFIG_TOML_FILE), format!(
            "[model_providers.{provider_id}]\nname = \"Test Provider\"\nbase_url = \"{endpoint}\"\nwire_api = \"responses\"\n\n[profiles.parent]\nmodel_provider = \"{provider_id}\"\nmodel = \"disk-profile-model\"\n"
        )).await.expect("write test configuration");
        let mut config = ConfigBuilder::default()
            .codex_home(home.path().to_path_buf())
            .cli_overrides(vec![(
                "model".into(),
                TomlValue::String("cli-model".into()),
            )])
            .harness_overrides(ConfigOverrides {
                config_profile: Some("parent".into()),
                ..Default::default()
            })
            .fallback_cwd(Some(home.path().to_path_buf()))
            .build()
            .await
            .expect("load parent configuration");
        // Spawn applies the parent's live selection (or validated spawn
        // override) after loading the disk/profile/CLI configuration.
        config.model = Some(effective_model.into());
        let path = write_role_config(&home, "worker.md",
            "---\nname: worker\ndescription: Worker.\nmodel: inherit\n---\nContinue the assignment.\n"
        ).await;
        config.agent_roles.insert(
            "worker".into(),
            AgentRoleConfig {
                source_path: Some(path),
                ..Default::default()
            },
        );
        let layer = load_agent_role_layer(&config, "worker")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            layer.developer_instructions(),
            Some("Continue the assignment.")
        );
        apply_role_to_config(&mut config, Some("worker"))
            .await
            .unwrap();
        assert_eq!(config.model.as_deref(), Some(effective_model));
        assert_eq!(config.model_provider_id, provider_id);
        assert_eq!(config.active_profile.as_deref(), Some("parent"));
        // The stack records loaded profile values; the runtime selection above
        // is preserved separately in Config.model.
        assert_eq!(
            config.config_layer_stack.effective_config()["model"].as_str(),
            Some("disk-profile-model")
        );
        assert_eq!(
            config.developer_instructions.as_deref(),
            Some("Continue the assignment.")
        );
    }
}

#[tokio::test]
async fn reloading_inherit_role_keeps_corrected_runtime_model_over_old_role_layer() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let path = write_role_config(&home, "worker.md",
        "---\nname: worker\ndescription: Worker.\nmodel: inherit\n---\nContinue the original assignment.\n"
    ).await;
    config.agent_roles.insert(
        "worker".into(),
        AgentRoleConfig {
            source_path: Some(path),
            ..Default::default()
        },
    );
    // Model the old persisted role layer, then the effective selection supplied
    // by the existing run-config update/resume owner before the next turn.
    let mut layers: Vec<_> = config
        .config_layer_stack
        .get_layers(ConfigLayerStackOrdering::LowestPrecedenceFirst, true)
        .into_iter()
        .cloned()
        .collect();
    layers.push(config_service::ConfigLayerEntry::new(
        ConfigLayerSource::SessionFlags,
        toml::toml! { model = "inherit" }.into(),
    ));
    config.config_layer_stack = config_service::ConfigLayerStack::new(
        layers,
        config.config_layer_stack.requirements().clone(),
        config.config_layer_stack.requirements_toml().clone(),
    )
    .unwrap();
    config.model = Some("ep-corrected".into());
    apply_role_to_config(&mut config, Some("worker"))
        .await
        .unwrap();
    assert_eq!(config.model.as_deref(), Some("ep-corrected"));
    assert_eq!(
        config.config_layer_stack.effective_config()["model"].as_str(),
        Some("ep-corrected")
    );
    assert_eq!(
        config.developer_instructions.as_deref(),
        Some("Continue the original assignment.")
    );
}

#[tokio::test]
async fn apply_external_empty_explorer_role_preserves_current_model_and_reasoning_effort() {
    let (_home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let before_layers = session_flags_layer_count(&config);
    config.model = Some("gpt-5.4-mini".to_string());
    config.model_reasoning_effort = Some(ReasoningEffort::HIGH);
    config.agent_roles.insert(
        "explorer".to_string(),
        AgentRoleConfig {
            description: Some("External explorer.".to_string()),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("explorer"))
        .await
        .expect("external explorer role should apply");

    assert_eq!(config.model.as_deref(), Some("gpt-5.4-mini"));
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    assert_eq!(session_flags_layer_count(&config), before_layers);
}

#[tokio::test]
async fn apply_role_returns_unavailable_for_missing_user_role_file() {
    let (_home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(PathBuf::from("/path/does/not/exist.toml")),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    let err = apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect_err("missing role file should fail");

    assert_eq!(err, AGENT_TYPE_UNAVAILABLE_ERROR);
}

#[tokio::test]
async fn apply_role_returns_unavailable_for_invalid_user_role_toml() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_path = write_role_config(&home, "invalid-role.toml", "model = [").await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    let err = apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect_err("invalid role file should fail");

    assert_eq!(err, AGENT_TYPE_UNAVAILABLE_ERROR);
}

#[tokio::test]
async fn apply_role_ignores_agent_metadata_fields_in_user_role_file() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_path = write_role_config(
        &home,
        "metadata-role.toml",
        r#"
name = "archivist"
description = "Role metadata"
nickname_candidates = ["Hypatia"]
developer_instructions = "Stay focused"
model = "role-model"
"#,
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.model.as_deref(), Some("role-model"));
}

#[tokio::test]
async fn apply_role_loads_markdown_agent_definition() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    let role_path = write_role_config(
        &home,
        "reviewer.md",
        r#"---
name: reviewer
description: Review code.
model: gpt-5.4
effort: high
tools:
  - exec_command
skills:
  - code-review
---

Review the code carefully.
"#,
    )
    .await;
    config.agent_roles.insert(
        "reviewer".to_string(),
        AgentRoleConfig {
            description: Some("Review code.".to_string()),
            config_file: Some(role_path),
            nickname_candidates: None,
            tool_allowlist: AgentCapabilityAllowlist::Patterns(vec!["exec_command".to_string()]),
            skill_allowlist: AgentCapabilityAllowlist::Patterns(vec!["code-review".to_string()]),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("reviewer"))
        .await
        .expect("markdown role should apply");

    assert_eq!(config.model.as_deref(), Some("gpt-5.4"));
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    assert_eq!(
        config.developer_instructions.as_deref(),
        Some("Review the code carefully.")
    );
    assert_eq!(
        config.agent_tool_patterns,
        Some(vec!["exec_command".to_string()])
    );
    assert_eq!(
        config.agent_skill_patterns,
        Some(vec!["code-review".to_string()])
    );
}

#[tokio::test]
async fn apply_role_inherits_parent_agent_tool_and_skill_patterns_when_unspecified() {
    let (home, mut config) = test_config_with_cli_overrides(Vec::new()).await;
    config.agent_tool_patterns = Some(vec!["exec_command".to_string()]);
    config.agent_skill_patterns = Some(vec!["lark*".to_string()]);
    let role_path = write_role_config(
        &home,
        "child.md",
        r#"---
name: child
description: Child agent.
---

Child instructions.
"#,
    )
    .await;
    config.agent_roles.insert(
        "child".to_string(),
        AgentRoleConfig {
            description: Some("Child agent.".to_string()),
            config_file: Some(role_path),
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("child"))
        .await
        .expect("child role should apply");

    assert_eq!(
        config.agent_tool_patterns,
        Some(vec!["exec_command".to_string()])
    );
    assert_eq!(config.agent_skill_patterns, Some(vec!["lark*".to_string()]));
}

#[tokio::test]
async fn apply_role_preserves_unspecified_keys() {
    let (home, mut config) = test_config_with_cli_overrides(vec![(
        "model".to_string(),
        TomlValue::String("base-model".to_string()),
    )])
    .await;
    config.codex_linux_sandbox_exe = Some(PathBuf::from("/tmp/codex-linux-sandbox"));
    config.main_execve_wrapper_exe = Some(PathBuf::from("/tmp/codex-execve-wrapper"));
    let role_path = write_role_config(
        &home,
        "effort-only.toml",
        "developer_instructions = \"Stay focused\"\nmodel_reasoning_effort = \"high\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.model.as_deref(), Some("base-model"));
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    assert_eq!(
        config.codex_linux_sandbox_exe,
        Some(PathBuf::from("/tmp/codex-linux-sandbox"))
    );
    assert_eq!(
        config.main_execve_wrapper_exe,
        Some(PathBuf::from("/tmp/codex-execve-wrapper"))
    );
}

#[tokio::test]
async fn apply_role_preserves_active_profile_and_model_provider() {
    let home = TempDir::new().expect("create temp dir");
    tokio::fs::write(
        home.path().join(CONFIG_TOML_FILE),
        r#"
[model_providers.test-provider]
name = "Test Provider"
base_url = "https://example.com/v1"
env_key = "TEST_PROVIDER_API_KEY"
wire_api = "responses"

[profiles.test-profile]
model_provider = "test-provider"
"#,
    )
    .await
    .expect("write config.toml");
    let mut config = ConfigBuilder::default()
        .codex_home(home.path().to_path_buf())
        .harness_overrides(ConfigOverrides {
            config_profile: Some("test-profile".to_string()),
            ..Default::default()
        })
        .fallback_cwd(Some(home.path().to_path_buf()))
        .build()
        .await
        .expect("load config");
    let role_path = write_role_config(
        &home,
        "empty-role.toml",
        "developer_instructions = \"Stay focused\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.active_profile.as_deref(), Some("test-profile"));
    assert_eq!(config.model_provider_id, "test-provider");
    assert_eq!(config.model_provider.name, "Test Provider");
}

#[tokio::test]
async fn apply_role_top_level_profile_settings_override_preserved_profile() {
    let home = TempDir::new().expect("create temp dir");
    tokio::fs::write(
        home.path().join(CONFIG_TOML_FILE),
        r#"
[profiles.base-profile]
model = "profile-model"
model_reasoning_effort = "low"
model_reasoning_summary = "concise"
model_verbosity = "low"
"#,
    )
    .await
    .expect("write config.toml");
    let mut config = ConfigBuilder::default()
        .codex_home(home.path().to_path_buf())
        .harness_overrides(ConfigOverrides {
            config_profile: Some("base-profile".to_string()),
            ..Default::default()
        })
        .fallback_cwd(Some(home.path().to_path_buf()))
        .build()
        .await
        .expect("load config");
    let role_path = write_role_config(
        &home,
        "top-level-profile-settings-role.toml",
        r#"developer_instructions = "Stay focused"
model = "role-model"
model_reasoning_effort = "high"
model_reasoning_summary = "detailed"
model_verbosity = "high"
"#,
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.active_profile.as_deref(), Some("base-profile"));
    assert_eq!(config.model.as_deref(), Some("role-model"));
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    assert_eq!(
        config.model_reasoning_summary,
        Some(ReasoningSummary::Detailed)
    );
    assert_eq!(config.model_verbosity, Some(Verbosity::High));
}

#[tokio::test]
async fn apply_role_uses_role_profile_instead_of_current_profile() {
    let home = TempDir::new().expect("create temp dir");
    tokio::fs::write(
        home.path().join(CONFIG_TOML_FILE),
        r#"
[model_providers.base-provider]
name = "Base Provider"
base_url = "https://base.example.com/v1"
env_key = "BASE_PROVIDER_API_KEY"
wire_api = "responses"

[model_providers.role-provider]
name = "Role Provider"
base_url = "https://role.example.com/v1"
env_key = "ROLE_PROVIDER_API_KEY"
wire_api = "responses"

[profiles.base-profile]
model_provider = "base-provider"

[profiles.role-profile]
model_provider = "role-provider"
"#,
    )
    .await
    .expect("write config.toml");
    let mut config = ConfigBuilder::default()
        .codex_home(home.path().to_path_buf())
        .harness_overrides(ConfigOverrides {
            config_profile: Some("base-profile".to_string()),
            ..Default::default()
        })
        .fallback_cwd(Some(home.path().to_path_buf()))
        .build()
        .await
        .expect("load config");
    let role_path = write_role_config(
        &home,
        "profile-role.toml",
        "developer_instructions = \"Stay focused\"\nprofile = \"role-profile\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.active_profile.as_deref(), Some("role-profile"));
    assert_eq!(config.model_provider_id, "role-provider");
    assert_eq!(config.model_provider.name, "Role Provider");
}

#[tokio::test]
async fn apply_role_uses_role_model_provider_instead_of_current_profile_provider() {
    let home = TempDir::new().expect("create temp dir");
    tokio::fs::write(
        home.path().join(CONFIG_TOML_FILE),
        r#"
[model_providers.base-provider]
name = "Base Provider"
base_url = "https://base.example.com/v1"
env_key = "BASE_PROVIDER_API_KEY"
wire_api = "responses"

[model_providers.role-provider]
name = "Role Provider"
base_url = "https://role.example.com/v1"
env_key = "ROLE_PROVIDER_API_KEY"
wire_api = "responses"

[profiles.base-profile]
model_provider = "base-provider"
"#,
    )
    .await
    .expect("write config.toml");
    let mut config = ConfigBuilder::default()
        .codex_home(home.path().to_path_buf())
        .harness_overrides(ConfigOverrides {
            config_profile: Some("base-profile".to_string()),
            ..Default::default()
        })
        .fallback_cwd(Some(home.path().to_path_buf()))
        .build()
        .await
        .expect("load config");
    let role_path = write_role_config(
        &home,
        "provider-role.toml",
        "developer_instructions = \"Stay focused\"\nmodel_provider = \"role-provider\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.active_profile, None);
    assert_eq!(config.model_provider_id, "role-provider");
    assert_eq!(config.model_provider.name, "Role Provider");
}

#[tokio::test]
async fn apply_role_uses_active_profile_model_provider_update() {
    let home = TempDir::new().expect("create temp dir");
    tokio::fs::write(
        home.path().join(CONFIG_TOML_FILE),
        r#"
[model_providers.base-provider]
name = "Base Provider"
base_url = "https://base.example.com/v1"
env_key = "BASE_PROVIDER_API_KEY"
wire_api = "responses"

[model_providers.role-provider]
name = "Role Provider"
base_url = "https://role.example.com/v1"
env_key = "ROLE_PROVIDER_API_KEY"
wire_api = "responses"

[profiles.base-profile]
model_provider = "base-provider"
model_reasoning_effort = "low"
"#,
    )
    .await
    .expect("write config.toml");
    let mut config = ConfigBuilder::default()
        .codex_home(home.path().to_path_buf())
        .harness_overrides(ConfigOverrides {
            config_profile: Some("base-profile".to_string()),
            ..Default::default()
        })
        .fallback_cwd(Some(home.path().to_path_buf()))
        .build()
        .await
        .expect("load config");
    let role_path = write_role_config(
        &home,
        "profile-edit-role.toml",
        r#"developer_instructions = "Stay focused"

[profiles.base-profile]
model_provider = "role-provider"
model_reasoning_effort = "high"
"#,
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    assert_eq!(config.active_profile.as_deref(), Some("base-profile"));
    assert_eq!(config.model_provider_id, "role-provider");
    assert_eq!(config.model_provider.name, "Role Provider");
    assert_eq!(config.model_reasoning_effort, Some(ReasoningEffort::HIGH));
    let reasoning_effort_owners = config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .filter(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .filter_map(|layer| layer.config.get("model_reasoning_effort").cloned())
        .collect::<Vec<_>>();
    assert_eq!(
        reasoning_effort_owners,
        vec![TomlValue::String("high".to_string())]
    );
}

#[tokio::test]
#[cfg(not(windows))]
async fn apply_role_does_not_materialize_default_sandbox_workspace_write_fields() {
    use protocol::protocol::SandboxPolicy;
    let (home, mut config) = test_config_with_cli_overrides(vec![
        (
            "sandbox_mode".to_string(),
            TomlValue::String("workspace-write".to_string()),
        ),
        (
            "sandbox_workspace_write.network_access".to_string(),
            TomlValue::Boolean(true),
        ),
    ])
    .await;
    let role_path = write_role_config(
        &home,
        "sandbox-role.toml",
        r#"developer_instructions = "Stay focused"

[sandbox_workspace_write]
writable_roots = ["./sandbox-root"]
"#,
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    let role_layer = config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .rfind(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .expect("expected a session flags layer");
    let sandbox_workspace_write = role_layer
        .config
        .get("sandbox_workspace_write")
        .and_then(TomlValue::as_table)
        .expect("role layer should include sandbox_workspace_write");
    assert_eq!(
        sandbox_workspace_write.contains_key("network_access"),
        false
    );
    assert_eq!(
        sandbox_workspace_write.contains_key("exclude_tmpdir_env_var"),
        false
    );
    assert_eq!(
        sandbox_workspace_write.contains_key("exclude_slash_tmp"),
        false
    );

    match &config.legacy_sandbox_policy() {
        SandboxPolicy::WorkspaceWrite { network_access, .. } => {
            assert_eq!(*network_access, true);
        }
        other => panic!("expected workspace-write sandbox policy, got {other:?}"),
    }
}

#[tokio::test]
async fn apply_role_takes_precedence_over_existing_session_flags_for_same_key() {
    let (home, mut config) = test_config_with_cli_overrides(vec![(
        "model".to_string(),
        TomlValue::String("cli-model".to_string()),
    )])
    .await;
    let before_layers = session_flags_layer_count(&config);
    let role_path = write_role_config(
        &home,
        "model-role.toml",
        "developer_instructions = \"Stay focused\"\nmodel = \"role-model\"",
    )
    .await;
    config.agent_roles.insert(
        "custom".to_string(),
        AgentRoleConfig {
            description: None,
            config_file: Some(role_path),
            nickname_candidates: None,
            ..Default::default()
        },
    );

    apply_role_to_config(&mut config, Some("custom"))
        .await
        .expect("custom role should apply");

    let session_layers = config
        .config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .filter(|layer| layer.name == ConfigLayerSource::SessionFlags)
        .collect::<Vec<_>>();

    assert_eq!(config.model.as_deref(), Some("role-model"));
    assert_eq!(before_layers, 1);
    assert_eq!(session_layers.len(), 3);
    assert_eq!(
        session_layers[0].config.get("model"),
        Some(&TomlValue::String("cli-model".to_string()))
    );
    assert_eq!(session_layers[1].config.get("model"), None);
    assert_eq!(
        session_layers[1].config.get("approval_policy"),
        Some(&TomlValue::String("on-request".to_string()))
    );
    assert_eq!(
        session_layers[1].config.get("approvals_reviewer"),
        Some(&TomlValue::String("user".to_string()))
    );
    assert_eq!(
        session_layers[1].config.get("personality"),
        Some(&TomlValue::String("pragmatic".to_string()))
    );
    assert_eq!(
        session_layers[2].config.get("model"),
        Some(&TomlValue::String("role-model".to_string()))
    );
    assert_eq!(
        session_layers[2].config.get("developer_instructions"),
        Some(&TomlValue::String("Stay focused".to_string()))
    );
}
