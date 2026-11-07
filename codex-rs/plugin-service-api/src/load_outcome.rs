use std::collections::HashMap;
use std::collections::HashSet;

use codex_utils_absolute_path::AbsolutePathBuf;

use crate::AppConnectorId;
use crate::PluginCapabilitySummary;
use crate::PluginHookSource;
use crate::PluginSkillRoot;

const MAX_CAPABILITY_SUMMARY_DESCRIPTION_LEN: usize = 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginAgentDir {
    pub plugin_id: String,
    pub path: AbsolutePathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LoadedPlugin<M> {
    pub config_name: String,
    pub manifest_name: Option<String>,
    pub manifest_description: Option<String>,
    pub root: AbsolutePathBuf,
    pub enabled: bool,
    pub skill_roots: Vec<AbsolutePathBuf>,
    pub disabled_skill_paths: HashSet<AbsolutePathBuf>,
    pub has_enabled_skills: bool,
    pub mcp_servers: HashMap<String, M>,
    pub apps: Vec<AppConnectorId>,
    pub hook_sources: Vec<PluginHookSource>,
    pub hook_load_warnings: Vec<String>,
    pub error: Option<String>,
}

impl<M> LoadedPlugin<M> {
    pub fn is_active(&self) -> bool {
        self.enabled && self.error.is_none()
    }
}

fn plugin_capability_summary_from_loaded<M>(
    plugin: &LoadedPlugin<M>,
) -> Option<PluginCapabilitySummary> {
    if !plugin.is_active() {
        return None;
    }
    if !plugin.has_enabled_skills && plugin.mcp_servers.is_empty() && plugin.apps.is_empty() {
        return None;
    }

    let mut mcp_server_names: Vec<String> = plugin.mcp_servers.keys().cloned().collect();
    mcp_server_names.sort_unstable();

    let summary = PluginCapabilitySummary {
        config_name: plugin.config_name.clone(),
        display_name: plugin
            .manifest_name
            .clone()
            .unwrap_or_else(|| plugin.config_name.clone()),
        description: prompt_safe_plugin_description(plugin.manifest_description.as_deref()),
        has_skills: plugin.has_enabled_skills,
        mcp_server_names,
        app_connector_ids: plugin.apps.clone(),
    };

    Some(summary)
}

pub fn prompt_safe_plugin_description(description: Option<&str>) -> Option<String> {
    let description = description?
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if description.is_empty() {
        return None;
    }

    Some(
        description
            .chars()
            .take(MAX_CAPABILITY_SUMMARY_DESCRIPTION_LEN)
            .collect(),
    )
}

#[derive(Debug, Clone, PartialEq)]
pub struct PluginLoadOutcome<M> {
    plugins: Vec<LoadedPlugin<M>>,
    capability_summaries: Vec<PluginCapabilitySummary>,
}

impl<M: Clone> Default for PluginLoadOutcome<M> {
    fn default() -> Self {
        Self::from_plugins(Vec::new())
    }
}

impl<M: Clone> PluginLoadOutcome<M> {
    pub fn from_plugins(plugins: Vec<LoadedPlugin<M>>) -> Self {
        let capability_summaries = plugins
            .iter()
            .filter_map(plugin_capability_summary_from_loaded)
            .collect::<Vec<_>>();
        Self {
            plugins,
            capability_summaries,
        }
    }

    pub fn effective_plugin_skill_roots(&self) -> Vec<PluginSkillRoot> {
        let mut skill_roots = Vec::new();
        let mut seen_paths = HashSet::new();
        for plugin in self.plugins.iter().filter(|plugin| plugin.is_active()) {
            for path in &plugin.skill_roots {
                if seen_paths.insert(path.clone()) {
                    skill_roots.push(PluginSkillRoot {
                        path: path.clone(),
                        plugin_id: plugin.config_name.clone(),
                    });
                }
            }
        }

        skill_roots.sort_unstable_by(|a, b| a.path.cmp(&b.path));
        skill_roots
    }

    pub fn effective_plugin_agent_dirs(&self) -> Vec<PluginAgentDir> {
        let mut agent_dirs = self
            .plugins
            .iter()
            .filter(|plugin| plugin.is_active())
            .map(|plugin| PluginAgentDir {
                plugin_id: plugin.config_name.clone(),
                path: plugin.root.join("agents"),
            })
            .collect::<Vec<_>>();
        agent_dirs.sort_unstable_by(|left, right| {
            left.path
                .cmp(&right.path)
                .then_with(|| left.plugin_id.cmp(&right.plugin_id))
        });
        agent_dirs.dedup_by(|left, right| left.path == right.path);
        agent_dirs
    }

    pub fn effective_mcp_servers(&self) -> HashMap<String, M> {
        let mut mcp_servers = HashMap::new();
        for plugin in self.plugins.iter().filter(|plugin| plugin.is_active()) {
            for (name, config) in &plugin.mcp_servers {
                mcp_servers
                    .entry(name.clone())
                    .or_insert_with(|| config.clone());
            }
        }
        mcp_servers
    }

    pub fn effective_apps(&self) -> Vec<AppConnectorId> {
        let mut apps = Vec::new();
        let mut seen_connector_ids = HashSet::new();

        for plugin in self.plugins.iter().filter(|plugin| plugin.is_active()) {
            for connector_id in &plugin.apps {
                if seen_connector_ids.insert(connector_id.clone()) {
                    apps.push(connector_id.clone());
                }
            }
        }

        apps
    }

    pub fn effective_plugin_hook_sources(&self) -> Vec<PluginHookSource> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.is_active())
            .flat_map(|plugin| plugin.hook_sources.iter().cloned())
            .collect()
    }

    pub fn effective_plugin_hook_warnings(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter(|plugin| plugin.is_active())
            .flat_map(|plugin| plugin.hook_load_warnings.iter().cloned())
            .collect()
    }

    pub fn capability_summaries(&self) -> &[PluginCapabilitySummary] {
        &self.capability_summaries
    }

    pub fn plugins(&self) -> &[LoadedPlugin<M>] {
        &self.plugins
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_path(name: &str) -> AbsolutePathBuf {
        AbsolutePathBuf::from_absolute_path_checked(std::env::temp_dir().join(name))
            .expect("absolute temp path")
    }

    fn loaded_plugin(config_name: &str, skill_roots: Vec<AbsolutePathBuf>) -> LoadedPlugin<()> {
        LoadedPlugin {
            config_name: config_name.to_string(),
            manifest_name: None,
            manifest_description: None,
            root: test_path(config_name),
            enabled: true,
            skill_roots,
            disabled_skill_paths: HashSet::new(),
            has_enabled_skills: true,
            mcp_servers: HashMap::new(),
            apps: Vec::new(),
            hook_sources: Vec::new(),
            hook_load_warnings: Vec::new(),
            error: None,
        }
    }

    #[test]
    fn capability_summaries_preserve_eligibility_and_original_plugins() {
        let mut skills = loaded_plugin("skills@test", vec![test_path("skills")]);
        skills.manifest_description = Some(" \u{2003}λ\n 💡 ".to_string());
        let mut mcp = loaded_plugin("mcp@test", Vec::new());
        mcp.has_enabled_skills = false;
        mcp.manifest_name = Some(String::new());
        mcp.mcp_servers = HashMap::from([
            ("z".to_string(), ()),
            (String::new(), ()),
            ("a".to_string(), ()),
        ]);
        let mut apps = loaded_plugin("apps@test", Vec::new());
        apps.has_enabled_skills = false;
        apps.apps = vec![
            AppConnectorId("b".to_string()),
            AppConnectorId("a".to_string()),
            AppConnectorId("b".to_string()),
        ];
        let mut empty = loaded_plugin("empty@test", vec![test_path("empty-skills")]);
        empty.has_enabled_skills = false;
        empty.manifest_description = Some("unused description".to_string());
        empty.disabled_skill_paths.insert(test_path("disabled/SKILL.md"));
        empty.hook_sources.push(PluginHookSource {
            plugin_id: crate::PluginId::new("empty".to_string(), "test".to_string()).unwrap(),
            plugin_root: empty.root.clone(),
            plugin_data_root: empty.root.join("data"),
            source_path: empty.root.join("hooks.json"),
            source_relative_path: "hooks.json".to_string(),
            hooks: codex_config_types::HookEventsToml::default(),
        });
        empty.hook_load_warnings.push("retained warning".to_string());
        let mut inactive = skills.clone();
        inactive.config_name = "inactive@test".to_string();
        inactive.enabled = false;
        let mut failed = mcp.clone();
        failed.config_name = "failed@test".to_string();
        failed.error = Some("manifest error".to_string());
        let plugins = vec![inactive, apps, empty, skills, failed, mcp];
        let original_plugins = plugins.clone();
        let outcome = PluginLoadOutcome::from_plugins(plugins);
        let expected = [
            PluginCapabilitySummary {
                config_name: "apps@test".to_string(),
                display_name: "apps@test".to_string(),
                description: None,
                has_skills: false,
                mcp_server_names: Vec::new(),
                app_connector_ids: vec![
                    AppConnectorId("b".to_string()),
                    AppConnectorId("a".to_string()),
                    AppConnectorId("b".to_string()),
                ],
            },
            PluginCapabilitySummary {
                config_name: "skills@test".to_string(),
                display_name: "skills@test".to_string(),
                description: Some("λ 💡".to_string()),
                has_skills: true,
                mcp_server_names: Vec::new(),
                app_connector_ids: Vec::new(),
            },
            PluginCapabilitySummary {
                config_name: "mcp@test".to_string(),
                display_name: String::new(),
                description: None,
                has_skills: false,
                mcp_server_names: vec![String::new(), "a".to_string(), "z".to_string()],
                app_connector_ids: Vec::new(),
            },
        ];
        assert_eq!(outcome.capability_summaries(), expected.as_slice());
        assert_eq!(outcome.capability_summaries(), expected.as_slice());
        assert_eq!(outcome.plugins(), original_plugins.as_slice());
    }

    #[test]
    fn effective_plugin_skill_roots_filters_inactive_plugins_and_sorts_paths() {
        let alpha_root = test_path("alpha-skills");
        let zeta_root = test_path("zeta-skills");
        let mut disabled = loaded_plugin("disabled@test", vec![alpha_root.clone()]);
        disabled.enabled = false;
        let mut failed = loaded_plugin("failed@test", vec![zeta_root.clone()]);
        failed.error = Some("manifest load failed".to_string());
        let outcome = PluginLoadOutcome::from_plugins(vec![
            disabled,
            failed,
            loaded_plugin("zeta@test", vec![zeta_root.clone(), alpha_root.clone()]),
        ]);

        assert_eq!(
            outcome.effective_plugin_skill_roots(),
            vec![
                PluginSkillRoot {
                    path: alpha_root,
                    plugin_id: "zeta@test".to_string(),
                },
                PluginSkillRoot {
                    path: zeta_root,
                    plugin_id: "zeta@test".to_string(),
                },
            ]
        );
    }

    #[test]
    fn effective_plugin_skill_roots_preserves_first_plugin_for_shared_root() {
        let shared_root = test_path("shared-skills");
        let outcome = PluginLoadOutcome::from_plugins(vec![
            loaded_plugin("zeta@test", vec![shared_root.clone()]),
            loaded_plugin("alpha@test", vec![shared_root.clone()]),
        ]);

        assert_eq!(
            outcome.effective_plugin_skill_roots(),
            vec![PluginSkillRoot {
                path: shared_root,
                plugin_id: "zeta@test".to_string(),
            }]
        );
    }

    #[test]
    fn effective_plugin_agent_dirs_uses_active_plugin_roots() {
        let mut inactive = loaded_plugin("inactive@test", Vec::new());
        inactive.enabled = false;
        let mut failed = loaded_plugin("failed@test", Vec::new());
        failed.error = Some("boom".to_string());
        let outcome = PluginLoadOutcome::from_plugins(vec![
            loaded_plugin("zeta@test", Vec::new()),
            inactive,
            loaded_plugin("alpha@test", Vec::new()),
            failed,
        ]);

        assert_eq!(
            vec![
                PluginAgentDir {
                    plugin_id: "alpha@test".to_string(),
                    path: test_path("alpha@test").join("agents"),
                },
                PluginAgentDir {
                    plugin_id: "zeta@test".to_string(),
                    path: test_path("zeta@test").join("agents"),
                },
            ],
            outcome.effective_plugin_agent_dirs()
        );
    }
}
