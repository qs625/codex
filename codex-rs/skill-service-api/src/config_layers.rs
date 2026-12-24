use config_types::ConfigLayerSource;
use utils_absolute_path::AbsolutePathBuf;
use toml::Value as TomlValue;

#[derive(Debug, Clone, PartialEq)]
pub struct SkillConfigLayerEntry {
    pub name: ConfigLayerSource,
    pub config: TomlValue,
    config_folder: Option<AbsolutePathBuf>,
    disabled: bool,
}

impl SkillConfigLayerEntry {
    pub fn new_with_config_folder(
        name: ConfigLayerSource,
        config: TomlValue,
        config_folder: Option<AbsolutePathBuf>,
        disabled: bool,
    ) -> Self {
        Self {
            name,
            config,
            config_folder,
            disabled,
        }
    }

    pub fn config_folder(&self) -> Option<AbsolutePathBuf> {
        self.config_folder.clone()
    }

    fn is_disabled(&self) -> bool {
        self.disabled
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkillConfigLayerStackOrdering {
    LowestPrecedenceFirst,
    HighestPrecedenceFirst,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct SkillConfigLayerStack {
    layers: Vec<SkillConfigLayerEntry>,
}

impl SkillConfigLayerStack {
    pub fn new(layers: Vec<SkillConfigLayerEntry>) -> Self {
        Self { layers }
    }

    pub fn get_layers(
        &self,
        ordering: SkillConfigLayerStackOrdering,
        include_disabled: bool,
    ) -> Vec<&SkillConfigLayerEntry> {
        let mut layers = self
            .layers
            .iter()
            .filter(|layer| include_disabled || !layer.is_disabled())
            .collect::<Vec<_>>();
        if ordering == SkillConfigLayerStackOrdering::HighestPrecedenceFirst {
            layers.reverse();
        }
        layers
    }

    pub fn effective_config_without_project_layers(&self) -> TomlValue {
        let mut merged = TomlValue::Table(toml::map::Map::new());
        for layer in self.get_layers(
            SkillConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ false,
        ) {
            if matches!(layer.name, ConfigLayerSource::Project { .. }) {
                continue;
            }
            config_state::merge_toml_values(&mut merged, &layer.config);
        }
        merged
    }

    pub fn effective_config(&self) -> TomlValue {
        let mut merged = TomlValue::Table(toml::map::Map::new());
        for layer in self.get_layers(
            SkillConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ false,
        ) {
            config_state::merge_toml_values(&mut merged, &layer.config);
        }
        merged
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn parse_toml(value: &str) -> TomlValue {
        toml::from_str(value).expect("TOML should parse")
    }

    #[test]
    fn effective_config_normalizes_legacy_key_aliases() {
        let stack = SkillConfigLayerStack::new(vec![
            SkillConfigLayerEntry::new_with_config_folder(
                ConfigLayerSource::SessionFlags,
                parse_toml(
                    r#"
[memories]
no_memories_if_mcp_or_web_search = false
"#,
                ),
                /*config_folder*/ None,
                /*disabled*/ false,
            ),
            SkillConfigLayerEntry::new_with_config_folder(
                ConfigLayerSource::SessionFlags,
                parse_toml(
                    r#"
[memories]
disable_on_external_context = true
"#,
                ),
                /*config_folder*/ None,
                /*disabled*/ false,
            ),
        ]);

        assert_eq!(
            stack.effective_config(),
            parse_toml(
                r#"
[memories]
disable_on_external_context = true
"#
            )
        );
    }
}
