use super::*;
use pretty_assertions::assert_eq;
use tempfile::TempDir;

#[test]
fn role_derived_origin_is_internal_and_defaults_to_caller() {
    let value: TomlValue = toml::from_str("[skills]\ninclude_instructions = false").unwrap();
    let plain = ConfigLayerEntry::new(ConfigLayerSource::SessionFlags, value.clone());
    let raw = ConfigLayerEntry::new_with_raw_toml(
        ConfigLayerSource::SessionFlags, value.clone(), "source".into(),
    );
    let disabled = ConfigLayerEntry::new_disabled(
        ConfigLayerSource::SessionFlags, value, "test disabled",
    );
    for layer in [&plain, &raw, &disabled] {
        assert!(!layer.is_role_derived());
        let marked = layer.clone().with_role_derived_origin();
        assert!(marked.is_role_derived());
        assert!(marked.clone().is_role_derived());
        assert_ne!(*layer, marked, "internal provenance participates in equality");
        assert_eq!(layer.version, marked.version);
        assert_eq!(layer.metadata(), marked.metadata());
        assert_eq!(layer.as_layer(), marked.as_layer());
        assert_eq!(layer.raw_toml(), marked.raw_toml());
        assert_eq!(layer.is_disabled(), marked.is_disabled());
    }
}

fn test_user_config_path(temp_dir: &TempDir, file_name: &str) -> AbsolutePathBuf {
    AbsolutePathBuf::from_absolute_path(temp_dir.path().join(file_name))
        .expect("test user config path should be absolute")
}

#[test]
fn caller_capability_projection_retains_entry_facts_and_only_top_level_flags() {
    let raw = "profile = 'caller'\nmodel = 'old'\n[skills]\ninclude_instructions = false\n[features]\nplugins = false\n[profiles.caller]\nmodel = 'profile-model'\n";
    let folder = TempDir::new().unwrap();
    let hooks = AbsolutePathBuf::from_absolute_path(folder.path()).unwrap();
    let layer = ConfigLayerEntry::new_with_raw_toml(
        ConfigLayerSource::SessionFlags, toml::from_str(raw).unwrap(), raw.into(),
    ).with_hooks_config_folder_override(Some(hooks));
    let mut disabled = layer.clone();
    disabled.disabled_reason = Some("disabled fixture".into());
    for original in [layer, disabled] {
        let projected = original.caller_capability_flags().unwrap().unwrap();
        assert_eq!(projected.name, original.name);
        assert_eq!(projected.disabled_reason, original.disabled_reason);
        assert_eq!(projected.hooks_config_folder(), original.hooks_config_folder());
        assert_eq!(projected.config.as_table().unwrap().len(), 2);
        assert_eq!(projected.config["skills"]["include_instructions"].as_bool(), Some(false));
        assert_eq!(projected.config["features"]["plugins"].as_bool(), Some(false));
        assert_eq!(toml::from_str::<TomlValue>(projected.raw_toml().unwrap()).unwrap(), projected.config);
        assert_eq!(projected.version, version_for_toml(&projected.config));
        assert!(original.with_role_derived_origin().caller_capability_flags().unwrap().is_none());
    }
}

#[test]
fn origins_use_canonical_key_aliases() {
    let layer = ConfigLayerEntry::new(
        ConfigLayerSource::SessionFlags,
        toml::from_str(
            r#"
[memories]
no_memories_if_mcp_or_web_search = true
"#,
        )
        .expect("config TOML should parse"),
    );
    let metadata = layer.metadata();
    let stack = ConfigLayerStack::new(
        vec![layer],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("single layer stack should be valid");

    let origins = stack.origins();

    assert_eq!(
        origins.get("memories.disable_on_external_context"),
        Some(&metadata)
    );
    assert!(
        !origins.contains_key("memories.no_memories_if_mcp_or_web_search"),
        "legacy key should be canonicalized before origin recording"
    );
}

#[test]
fn active_user_layer_is_highest_precedence_user_layer() {
    let temp_dir = TempDir::new().expect("tempdir");
    let base_file = test_user_config_path(&temp_dir, "config.toml");
    let profile_file = test_user_config_path(&temp_dir, "work.config.toml");
    let base_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: base_file,
            profile: None,
        },
        toml::from_str(
            r#"
model = "base"
approval_policy = "on-failure"
"#,
        )
        .expect("base config"),
    );
    let profile_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: profile_file.clone(),
            profile: Some("work".to_string()),
        },
        toml::from_str(r#"model = "profile""#).expect("profile config"),
    );
    let stack = ConfigLayerStack::new(
        vec![base_layer, profile_layer],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("multiple user layers should be valid");

    assert_eq!(stack.get_user_config_file(), Some(&profile_file));
    assert_eq!(
        stack
            .effective_user_config()
            .expect("merged user config")
            .get("model")
            .and_then(toml::Value::as_str),
        Some("profile")
    );
    assert_eq!(
        stack
            .effective_user_config()
            .expect("merged user config")
            .get("approval_policy")
            .and_then(toml::Value::as_str),
        Some("on-failure")
    );
}

#[test]
fn with_user_config_updates_matching_user_layer_without_replacing_active_profile() {
    let temp_dir = TempDir::new().expect("tempdir");
    let base_file = test_user_config_path(&temp_dir, "config.toml");
    let profile_file = test_user_config_path(&temp_dir, "work.config.toml");
    let base_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: base_file.clone(),
            profile: None,
        },
        toml::from_str(r#"model = "base""#).expect("base config"),
    );
    let profile_layer = ConfigLayerEntry::new(
        ConfigLayerSource::User {
            file: profile_file.clone(),
            profile: Some("work".to_string()),
        },
        toml::from_str(r#"approval_policy = "on-failure""#).expect("profile config"),
    );
    let stack = ConfigLayerStack::new(
        vec![base_layer, profile_layer],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("multiple user layers should be valid");

    let updated = stack.with_user_config(
        &base_file,
        toml::from_str(r#"model = "updated-base""#).expect("updated base config"),
    );

    assert_eq!(updated.get_user_config_file(), Some(&profile_file));
    assert_eq!(
        updated
            .effective_user_config()
            .expect("merged user config")
            .get("model")
            .and_then(toml::Value::as_str),
        Some("updated-base")
    );
    assert_eq!(
        updated
            .effective_user_config()
            .expect("merged user config")
            .get("approval_policy")
            .and_then(toml::Value::as_str),
        Some("on-failure")
    );
}

#[test]
fn with_project_layers_from_replaces_all_project_layers_and_preserves_other_layers() {
    let temp_dir = TempDir::new().expect("tempdir");
    let user_file = test_user_config_path(&temp_dir, "config.toml");
    let old_project_folder = test_user_config_path(&temp_dir, "old/.morpheus");
    let new_root_project_folder = test_user_config_path(&temp_dir, "new/.morpheus");
    let new_nested_project_folder = test_user_config_path(&temp_dir, "new/nested/.morpheus");
    let current = ConfigLayerStack::new(
        vec![
            ConfigLayerEntry::new(
                ConfigLayerSource::User {
                    file: user_file.clone(),
                    profile: None,
                },
                toml::from_str(r#"model = "user""#).expect("user config"),
            ),
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: old_project_folder,
                },
                toml::from_str(r#"model = "old-project""#).expect("old project config"),
            ),
            ConfigLayerEntry::new(
                ConfigLayerSource::SessionFlags,
                toml::from_str(r#"model = "session""#).expect("session config"),
            ),
        ],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("current stack")
    .with_startup_warnings(vec!["stale project warning".to_string()]);
    let fresh = ConfigLayerStack::new(
        vec![
            ConfigLayerEntry::new(
                ConfigLayerSource::User {
                    file: user_file,
                    profile: None,
                },
                toml::from_str(r#"model = "fresh-user""#).expect("fresh user config"),
            ),
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: new_root_project_folder.clone(),
                },
                toml::from_str(r#"model = "root-project""#).expect("root project config"),
            ),
            ConfigLayerEntry::new_disabled(
                ConfigLayerSource::Project {
                    dot_codex_folder: new_nested_project_folder.clone(),
                },
                toml::from_str(r#"model = "nested-project""#).expect("nested project config"),
                "untrusted",
            ),
        ],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("fresh stack")
    .with_startup_warnings(vec!["fresh project warning".to_string()]);

    let replaced = current.with_project_layers_from(&fresh);
    let layers = replaced.get_layers(
        ConfigLayerStackOrdering::LowestPrecedenceFirst,
        /*include_disabled*/ true,
    );

    assert!(matches!(&layers[0].name, ConfigLayerSource::User { .. }));
    assert!(matches!(
        &layers[1].name,
        ConfigLayerSource::Project { dot_codex_folder }
            if dot_codex_folder == &new_root_project_folder
    ));
    assert!(matches!(
        &layers[2].name,
        ConfigLayerSource::Project { dot_codex_folder }
            if dot_codex_folder == &new_nested_project_folder
    ));
    assert!(layers[2].is_disabled());
    assert!(matches!(&layers[3].name, ConfigLayerSource::SessionFlags));
    assert_eq!(
        replaced
            .effective_config()
            .get("model")
            .and_then(toml::Value::as_str),
        Some("session")
    );
    assert_eq!(
        replaced.startup_warnings(),
        Some(["fresh project warning".to_string()].as_slice())
    );
}

#[test]
fn with_project_layers_from_removes_old_projects_when_fresh_stack_has_none() {
    let temp_dir = TempDir::new().expect("tempdir");
    let project_folder = test_user_config_path(&temp_dir, "project/.morpheus");
    let current = ConfigLayerStack::new(
        vec![
            ConfigLayerEntry::new(
                ConfigLayerSource::Project {
                    dot_codex_folder: project_folder,
                },
                toml::from_str(r#"model = "project""#).expect("project config"),
            ),
            ConfigLayerEntry::new(
                ConfigLayerSource::SessionFlags,
                toml::from_str(r#"model = "session""#).expect("session config"),
            ),
        ],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("current stack");
    let fresh = ConfigLayerStack::new(
        Vec::new(),
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("fresh stack");

    let replaced = current.with_project_layers_from(&fresh);
    let layers = replaced.get_layers(
        ConfigLayerStackOrdering::LowestPrecedenceFirst,
        /*include_disabled*/ true,
    );

    assert_eq!(layers.len(), 1);
    assert!(matches!(&layers[0].name, ConfigLayerSource::SessionFlags));
}
