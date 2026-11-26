use super::plugin_outcome_config_projection;
use crate::config_layers::PluginConfigLayerStack;
use crate::config_layers::PluginConfigLayerStackOrdering;
use codex_config_types::ConfigLayerSource;
use codex_utils_absolute_path::test_support::PathExt;
use config_service::version_for_toml;
use plugin_service_api::PluginConfigLayerEntry;

fn layer(name: ConfigLayerSource, config: &str) -> PluginConfigLayerEntry {
    PluginConfigLayerEntry::new_with_config_folder(
        name,
        toml::from_str(config).expect("valid toml"),
        None,
        false,
    )
}

fn stack(layers: Vec<PluginConfigLayerEntry>) -> PluginConfigLayerStack {
    PluginConfigLayerStack::new(layers)
}

fn fingerprint(stack: &PluginConfigLayerStack) -> String {
    version_for_toml(&plugin_outcome_config_projection(stack))
}

fn user_with(config: &str) -> PluginConfigLayerStack {
    stack(vec![layer(
        ConfigLayerSource::User {
            file: std::path::Path::new("/tmp/config.toml").abs(),
            profile: None,
        },
        config,
    )])
}

#[test]
fn session_flags_fields_never_read_by_plugin_loading_do_not_change_the_key() {
    let base = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let with_flags = stack(vec![
        layer(
            ConfigLayerSource::User {
                file: std::path::Path::new("/tmp/config.toml").abs(),
                profile: None,
            },
            "[plugins.\"sample@test\"]\nenabled = true\n",
        ),
        layer(
            ConfigLayerSource::SessionFlags,
            "developer_instructions = \"role:x\"\nmodel = \"m\"\nmodel_reasoning_effort = \"high\"\napproval_policy = \"never\"\nsandbox_mode = \"read-only\"\n",
        ),
    ]);
    assert_eq!(fingerprint(&base), fingerprint(&with_flags));
}

#[test]
fn plugin_table_change_changes_the_key() {
    let a = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let b = user_with("[plugins.\"sample@test\"]\nenabled = false\n");
    assert_ne!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn project_layer_plugins_are_not_read_by_plugin_loading() {
    // `configured_plugins_from_stack` reads only the user layer, so a project
    // layer that also sets `plugins` must not change the key.
    let base = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let with_project = stack(vec![
        layer(
            ConfigLayerSource::User {
                file: std::path::Path::new("/tmp/config.toml").abs(),
                profile: None,
            },
            "[plugins.\"sample@test\"]\nenabled = true\n",
        ),
        layer(
            ConfigLayerSource::Project {
                dot_codex_folder: std::path::Path::new("/repo/.codex").abs(),
            },
            "[plugins.\"sample@test\"]\nenabled = false\n",
        ),
    ]);
    assert_eq!(fingerprint(&base), fingerprint(&with_project));
}

#[test]
fn skill_rules_in_user_and_session_layers_change_the_key() {
    let base = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let user_rules = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nname = \"s\"\nenabled = false\n",
    );
    let session_rules = stack(vec![
        layer(
            ConfigLayerSource::User {
                file: std::path::Path::new("/tmp/config.toml").abs(),
                profile: None,
            },
            "[plugins.\"sample@test\"]\nenabled = true\n",
        ),
        layer(
            ConfigLayerSource::SessionFlags,
            "[[skills.config]]\nname = \"s\"\nenabled = false\n",
        ),
    ]);
    assert_ne!(fingerprint(&base), fingerprint(&user_rules));
    assert_ne!(fingerprint(&base), fingerprint(&session_rules));
}

#[test]
fn non_rule_skill_fields_do_not_change_the_key() {
    let a = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[skills]\ninclude_instructions = true\n",
    );
    let b = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[skills]\ninclude_instructions = false\n",
    );
    assert_eq!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn invalid_plugin_config_is_projected_raw_so_edits_miss() {
    // `plugins` must be a table of tables; a scalar is invalid and the loader
    // treats it as empty. Editing one invalid value to another must still miss.
    let a = user_with("plugins = 1\n");
    let b = user_with("plugins = 2\n");
    assert_ne!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn equal_plugin_config_is_stable_across_layer_ordering_noise() {
    // A disabled layer must not affect the key: the loader ignores disabled
    // layers when it merges the user config.
    let base = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let with_disabled = stack(vec![
        PluginConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::User {
                file: std::path::Path::new("/tmp/config.toml").abs(),
                profile: None,
            },
            toml::from_str("[plugins.\"sample@test\"]\nenabled = true\n").unwrap(),
            None,
            false,
        ),
        PluginConfigLayerEntry::new_with_config_folder(
            ConfigLayerSource::SessionFlags,
            toml::from_str("developer_instructions = \"ignored\"\n").unwrap(),
            None,
            true,
        ),
    ]);
    assert_eq!(fingerprint(&base), fingerprint(&with_disabled));
    let _ = PluginConfigLayerStackOrdering::LowestPrecedenceFirst;
}

#[test]
fn invalid_skills_config_is_projected_raw_so_edits_miss() {
    // The loader warns and skips a layer whose `skills` value fails to parse.
    // Two different invalid values must therefore still produce different keys,
    // so an edit re-runs the warning path instead of serving a stale outcome.
    let a = user_with("[plugins.\"sample@test\"]\nenabled = true\n[skills]\nconfig = 1\n");
    let b = user_with("[plugins.\"sample@test\"]\nenabled = true\n[skills]\nconfig = 2\n");
    assert_ne!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn skill_rule_order_is_part_of_the_key() {
    // Rule order changes the final enabled state (later rules win), so two
    // configs with the same rules in a different order must not share a key.
    let a = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n\
         [[skills.config]]\nname = \"s\"\nenabled = false\n\
         [[skills.config]]\nname = \"s\"\nenabled = true\n",
    );
    let b = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n\
         [[skills.config]]\nname = \"s\"\nenabled = true\n\
         [[skills.config]]\nname = \"s\"\nenabled = false\n",
    );
    assert_ne!(fingerprint(&a), fingerprint(&b));
}

#[test]
fn skill_name_selectors_are_trimmed_like_the_loader() {
    let padded = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nname = \"  s  \"\nenabled = false\n",
    );
    let plain = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nname = \"s\"\nenabled = false\n",
    );
    assert_eq!(fingerprint(&padded), fingerprint(&plain));
}

#[test]
fn dropped_skill_selectors_do_not_change_the_key() {
    // The loader drops entries with both selectors or neither, so they cannot
    // change the loaded outcome and must not change the key.
    let base = user_with("[plugins.\"sample@test\"]\nenabled = true\n");
    let both = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nname = \"s\"\npath = \"/tmp/x\"\nenabled = false\n",
    );
    let neither = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nenabled = false\n",
    );
    let empty_name = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n[[skills.config]]\nname = \"   \"\nenabled = false\n",
    );
    assert_eq!(fingerprint(&base), fingerprint(&both));
    assert_eq!(fingerprint(&base), fingerprint(&neither));
    assert_eq!(fingerprint(&base), fingerprint(&empty_name));
}

#[test]
fn later_rule_for_the_same_selector_replaces_the_earlier_one() {
    // The loader keeps only the last rule per selector, so a config whose
    // earlier duplicate is cancelled out must share the key of the single-rule
    // form with the same final state.
    let duplicate = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n\
         [[skills.config]]\nname = \"s\"\nenabled = false\n\
         [[skills.config]]\nname = \"s\"\nenabled = true\n",
    );
    let single = user_with(
        "[plugins.\"sample@test\"]\nenabled = true\n\
         [[skills.config]]\nname = \"s\"\nenabled = true\n",
    );
    assert_eq!(fingerprint(&duplicate), fingerprint(&single));
}
