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
            merge_toml_values(&mut merged, &layer.config);
        }
        merged
    }

    pub fn effective_config(&self) -> TomlValue {
        let mut merged = TomlValue::Table(toml::map::Map::new());
        for layer in self.get_layers(
            SkillConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ false,
        ) {
            merge_toml_values(&mut merged, &layer.config);
        }
        merged
    }
}

#[doc(hidden)]
pub fn merge_toml_values(base: &mut TomlValue, overlay: &TomlValue) {
    if let TomlValue::Table(overlay_table) = overlay
        && let TomlValue::Table(base_table) = base
    {
        for (key, value) in overlay_table {
            if let Some(existing) = base_table.get_mut(key) {
                merge_toml_values(existing, value);
            } else {
                base_table.insert(key.clone(), value.clone());
            }
        }
    } else {
        *base = overlay.clone();
    }
}
