use codex_config_state::ConfigLayerEntry;
use codex_config_state::ConfigLayerStack;
use codex_config_state::ConfigLayerStackOrdering;
use hooks_api::HookConfigLayerEntry;
use hooks_api::HookConfigLayerStack;
use hooks_api::HookManagedHooksRequirement;
use plugin_service_api::PluginConfigLayerEntry;
use plugin_service_api::PluginConfigLayerStack;
use skill_service_api::SkillConfigLayerEntry;
use skill_service_api::SkillConfigLayerStack;

use crate::Config;

pub fn child_uses_parent_exec_policy(parent_config: &Config, child_config: &Config) -> bool {
    fn exec_policy_config_folders(config: &Config) -> Vec<crate::AbsolutePathBuf> {
        config
            .config_layer_stack
            .get_layers(
                ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ false,
            )
            .into_iter()
            .filter_map(ConfigLayerEntry::config_folder)
            .collect()
    }

    exec_policy_config_folders(parent_config) == exec_policy_config_folders(child_config)
        && parent_config
            .config_layer_stack
            .ignore_user_and_project_exec_policy_rules()
            == child_config
                .config_layer_stack
                .ignore_user_and_project_exec_policy_rules()
        && parent_config.config_layer_stack.requirements().exec_policy
            == child_config.config_layer_stack.requirements().exec_policy
}

pub fn hook_config_layer_stack_from_config_layer_stack(
    config_layer_stack: &ConfigLayerStack,
) -> HookConfigLayerStack {
    let layers = config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .map(|layer| {
            HookConfigLayerEntry::new_with_hooks_config_folder(
                layer.name.clone(),
                layer.config.clone(),
                layer.hooks_config_folder(),
                layer.is_disabled(),
            )
        })
        .collect();
    let requirements = config_layer_stack.requirements();
    let managed_hooks =
        requirements
            .managed_hooks
            .as_ref()
            .map(|managed_hooks| HookManagedHooksRequirement {
                value: managed_hooks.get().clone(),
                source: managed_hooks.source.clone(),
            });
    HookConfigLayerStack::new(
        layers,
        requirements
            .allow_managed_hooks_only
            .as_ref()
            .is_some_and(|requirement| requirement.value),
        managed_hooks,
    )
}

pub fn skill_config_layer_stack_from_config_layer_stack(
    config_layer_stack: &ConfigLayerStack,
) -> SkillConfigLayerStack {
    let layers = config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .map(|layer| {
            SkillConfigLayerEntry::new_with_config_folder(
                layer.name.clone(),
                layer.config.clone(),
                layer.config_folder(),
                layer.is_disabled(),
            )
        })
        .collect();
    SkillConfigLayerStack::new(layers)
}

pub fn plugin_config_layer_stack_from_config_layer_stack(
    config_layer_stack: &ConfigLayerStack,
) -> PluginConfigLayerStack {
    let layers = config_layer_stack
        .get_layers(
            ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        )
        .into_iter()
        .map(|layer| {
            PluginConfigLayerEntry::new_with_config_folder(
                layer.name.clone(),
                layer.config.clone(),
                layer.config_folder(),
                layer.is_disabled(),
            )
        })
        .collect();
    PluginConfigLayerStack::new(layers)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConfigBuilder;
    use codex_config_requirements::ConfigRequirements;
    use codex_config_requirements::RequirementSource;
    use codex_config_requirements::RequirementsExecPolicy;
    use codex_config_requirements::Sourced;
    use codex_config_types::ConfigLayerSource;
    use permissions_service_api::Decision;
    use permissions_service_api::Policy;
    use tempfile::TempDir;
    use toml::Value as TomlValue;

    async fn test_config() -> (TempDir, Config) {
        let home = TempDir::new().expect("create temp dir");
        let config = ConfigBuilder::without_managed_config_for_tests()
            .codex_home(home.path().to_path_buf())
            .build()
            .await
            .expect("load default test config");
        (home, config)
    }

    #[tokio::test]
    async fn child_uses_parent_exec_policy_when_layer_stack_matches() {
        let (_home, parent_config) = test_config().await;
        let child_config = parent_config.clone();

        assert!(child_uses_parent_exec_policy(&parent_config, &child_config));
    }

    #[tokio::test]
    async fn child_uses_parent_exec_policy_when_non_exec_policy_layers_differ() {
        let (_home, parent_config) = test_config().await;
        let mut child_config = parent_config.clone();
        let mut layers: Vec<_> = child_config
            .config_layer_stack
            .get_layers(
                ConfigLayerStackOrdering::LowestPrecedenceFirst,
                /*include_disabled*/ true,
            )
            .into_iter()
            .cloned()
            .collect();
        layers.push(ConfigLayerEntry::new(
            ConfigLayerSource::SessionFlags,
            TomlValue::Table(Default::default()),
        ));
        child_config.config_layer_stack = ConfigLayerStack::new(
            layers,
            child_config.config_layer_stack.requirements().clone(),
            child_config.config_layer_stack.requirements_toml().clone(),
        )
        .expect("config layer stack");

        assert!(child_uses_parent_exec_policy(&parent_config, &child_config));
    }

    #[tokio::test]
    async fn child_does_not_use_parent_exec_policy_when_ignore_rules_differs() {
        let (_home, parent_config) = test_config().await;
        let mut child_config = parent_config.clone();
        child_config.config_layer_stack = child_config
            .config_layer_stack
            .with_user_and_project_exec_policy_rules_ignored(
                /*ignore_user_and_project_exec_policy_rules*/ true,
            );

        assert!(!child_uses_parent_exec_policy(
            &parent_config,
            &child_config
        ));
    }

    #[tokio::test]
    async fn child_does_not_use_parent_exec_policy_when_requirements_exec_policy_differs() {
        let (_home, parent_config) = test_config().await;
        let mut child_config = parent_config.clone();
        let mut requirements = ConfigRequirements {
            exec_policy: child_config
                .config_layer_stack
                .requirements()
                .exec_policy
                .clone(),
            ..ConfigRequirements::default()
        };
        let mut policy = Policy::empty();
        policy
            .add_prefix_rule(&["rm".to_string()], Decision::Forbidden)
            .expect("add prefix rule");
        requirements.exec_policy = Some(Sourced::new(
            RequirementsExecPolicy::new(policy),
            RequirementSource::Unknown,
        ));
        child_config.config_layer_stack = ConfigLayerStack::new(
            child_config
                .config_layer_stack
                .get_layers(
                    ConfigLayerStackOrdering::LowestPrecedenceFirst,
                    /*include_disabled*/ true,
                )
                .into_iter()
                .cloned()
                .collect(),
            requirements,
            child_config.config_layer_stack.requirements_toml().clone(),
        )
        .expect("config layer stack");

        assert!(!child_uses_parent_exec_policy(
            &parent_config,
            &child_config
        ));
    }
}
