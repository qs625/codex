use codex_context_manager::AvailablePluginsInstructions;
use codex_context_manager::ContextualUserFragment;
use plugin_service_api::PluginCapabilitySummary;
use pretty_assertions::assert_eq;
use protocol::user_input::UserInput;

use super::collect_explicit_plugin_mentions;
use super::render_explicit_plugin_instructions;

fn text_input(text: &str) -> UserInput {
    UserInput::Text {
        text: text.to_string(),
        text_elements: Vec::new(),
    }
}

fn plugin(config_name: &str, display_name: &str) -> PluginCapabilitySummary {
    PluginCapabilitySummary {
        config_name: config_name.to_string(),
        display_name: display_name.to_string(),
        description: None,
        has_skills: true,
        mcp_server_names: Vec::new(),
        app_connector_ids: Vec::new(),
    }
}

#[test]
fn collect_explicit_plugin_mentions_from_structured_paths() {
    let plugins = vec![
        plugin("sample@test", "sample"),
        plugin("other@test", "other"),
    ];

    let mentioned = collect_explicit_plugin_mentions(
        &[UserInput::Mention {
            name: "sample".to_string(),
            path: "plugin://sample@test".to_string(),
        }],
        &plugins,
    );

    assert_eq!(mentioned, vec![plugin("sample@test", "sample")]);
}

#[test]
fn collect_explicit_plugin_mentions_from_linked_text_mentions() {
    let plugins = vec![
        plugin("sample@test", "sample"),
        plugin("other@test", "other"),
    ];

    let mentioned = collect_explicit_plugin_mentions(
        &[text_input("use [@sample](plugin://sample@test)")],
        &plugins,
    );

    assert_eq!(mentioned, vec![plugin("sample@test", "sample")]);
}

#[test]
fn collect_explicit_plugin_mentions_dedupes_structured_and_linked_mentions() {
    let plugins = vec![
        plugin("sample@test", "sample"),
        plugin("other@test", "other"),
    ];

    let mentioned = collect_explicit_plugin_mentions(
        &[
            text_input("use [@sample](plugin://sample@test)"),
            UserInput::Mention {
                name: "sample".to_string(),
                path: "plugin://sample@test".to_string(),
            },
        ],
        &plugins,
    );

    assert_eq!(mentioned, vec![plugin("sample@test", "sample")]);
}

#[test]
fn collect_explicit_plugin_mentions_ignores_non_plugin_paths() {
    let plugins = vec![plugin("sample@test", "sample")];

    let mentioned = collect_explicit_plugin_mentions(
        &[text_input(
            "use [$app](app://calendar) and [$skill](skill://team/skill) and [$file](/tmp/file.txt)",
        )],
        &plugins,
    );

    assert_eq!(mentioned, Vec::<PluginCapabilitySummary>::new());
}

#[test]
fn collect_explicit_plugin_mentions_ignores_dollar_linked_plugin_mentions() {
    let plugins = vec![plugin("sample@test", "sample")];

    let mentioned = collect_explicit_plugin_mentions(
        &[text_input("use [$sample](plugin://sample@test)")],
        &plugins,
    );

    assert_eq!(mentioned, Vec::<PluginCapabilitySummary>::new());
}

#[test]
fn render_plugins_section_returns_none_for_empty_plugins() {
    assert_eq!(
        AvailablePluginsInstructions::from_plugins(&[]).map(|v| v.render()),
        None
    );
}

#[test]
fn render_plugins_section_includes_descriptions_and_skill_naming_guidance() {
    let rendered = AvailablePluginsInstructions::from_plugins(&[PluginCapabilitySummary {
        config_name: "sample@test".to_string(),
        display_name: "sample".to_string(),
        description: Some("inspect sample data".to_string()),
        has_skills: true,
        ..PluginCapabilitySummary::default()
    }])
    .map(|instructions| instructions.render())
    .expect("plugin section should render");

    assert!(rendered.starts_with("<plugins_instructions>\n"));
    assert!(rendered.contains("- `sample`: inspect sample data"));
    assert!(rendered.contains(
        "- Skill naming: If a plugin contributes skills, those skill entries are prefixed with `plugin_name:` in the Skills list."
    ));
    assert!(rendered.contains(
        "- Trigger rules: If the user explicitly names a plugin, prefer capabilities associated with that plugin for that turn."
    ));
    assert!(rendered.contains(
        "- Missing/blocked: If the user requests a plugin that is not listed above, or the plugin does not have relevant callable capabilities for the task, say so briefly and continue with the best fallback."
    ));
    assert!(rendered.ends_with("\n</plugins_instructions>"));
}

#[test]
fn render_explicit_plugin_instructions_includes_skill_prefix_without_visible_tools() {
    let rendered = render_explicit_plugin_instructions(&plugin("sample@test", "sample"), &[], &[])
        .expect("plugin skills should produce instructions");

    assert!(rendered.contains("Skills from this plugin are prefixed with `sample:`."));
    assert!(!rendered.contains("MCP servers from this plugin"));
    assert!(!rendered.contains("Apps from this plugin"));
}

#[test]
fn render_explicit_plugin_instructions_includes_skills_and_tools() {
    let rendered = render_explicit_plugin_instructions(
        &plugin("sample@test", "sample"),
        &["docs".to_string()],
        &["Calendar".to_string()],
    )
    .expect("rendered");

    assert!(rendered.contains("`sample`"));
    assert!(rendered.contains("`docs`"));
    assert!(rendered.contains("`Calendar`"));
}
