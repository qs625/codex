use std::collections::HashMap;
use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use codex_file_system::ExecutorFileSystem;
use codex_utils_absolute_path::AbsolutePathBuf;
use protocol::protocol::Product;
use protocol::protocol::SkillScope;

#[derive(Debug, Clone, PartialEq)]
pub struct SkillMetadata {
    pub name: String,
    pub description: String,
    pub short_description: Option<String>,
    pub interface: Option<SkillInterface>,
    pub dependencies: Option<SkillDependencies>,
    pub policy: Option<SkillPolicy>,
    /// Path to the SKILLS.md file that declares this skill.
    pub path_to_skills_md: AbsolutePathBuf,
    pub scope: SkillScope,
    pub plugin_id: Option<String>,
}

impl SkillMetadata {
    fn allow_implicit_invocation(&self) -> bool {
        self.policy
            .as_ref()
            .and_then(|policy| policy.allow_implicit_invocation)
            .unwrap_or(true)
    }

    pub fn matches_product_restriction_for_product(
        &self,
        restriction_product: Option<Product>,
    ) -> bool {
        match &self.policy {
            Some(policy) => {
                policy.products.is_empty()
                    || restriction_product.is_some_and(|product| {
                        product.matches_product_restriction(&policy.products)
                    })
            }
            None => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SkillPolicy {
    pub allow_implicit_invocation: Option<bool>,
    // TODO: Enforce product gating in Codex skill selection/injection instead of only parsing and
    // storing this metadata.
    pub products: Vec<Product>,
}

pub use plugin_service_api::SkillInterface;

#[cfg(test)]
mod skill_interface_tests {
    use super::SkillInterface;
    use codex_utils_absolute_path::AbsolutePathBuf;
    use serde_json::json;

    #[test]
    fn skill_interface_old_path_preserves_shared_identity_and_eq() {
        fn require_eq<T: Eq>(value: T) -> T {
            value
        }
        let shared = plugin_service_api::SkillInterface {
            display_name: Some("Display".to_string()),
            short_description: Some("Short".to_string()),
            icon_small: None,
            icon_large: None,
            brand_color: None,
            default_prompt: None,
        };
        let old_path: SkillInterface = require_eq(shared.clone());
        let shared_again: plugin_service_api::SkillInterface = old_path;
        assert_eq!(shared_again, shared);
    }

    #[test]
    fn skill_interface_preserves_literal_camel_case_contract() {
        let small = AbsolutePathBuf::try_from(std::env::temp_dir().join("small.png")).unwrap();
        let large = AbsolutePathBuf::try_from(std::env::temp_dir().join("large.png")).unwrap();
        let literal = json!({
            "displayName": "Display",
            "shortDescription": "Short",
            "iconSmall": small,
            "iconLarge": large,
            "brandColor": "#123456",
            "defaultPrompt": "Prompt",
        });
        let value: SkillInterface = serde_json::from_value(literal.clone()).unwrap();
        assert_eq!(value.display_name.as_deref(), Some("Display"));
        assert_eq!(value.short_description.as_deref(), Some("Short"));
        assert_eq!(value.icon_small, Some(small));
        assert_eq!(value.icon_large, Some(large));
        assert_eq!(value.brand_color.as_deref(), Some("#123456"));
        assert_eq!(value.default_prompt.as_deref(), Some("Prompt"));
        assert_eq!(serde_json::to_value(value).unwrap(), literal);

        let nulls = json!({
            "displayName": null,
            "shortDescription": null,
            "iconSmall": null,
            "iconLarge": null,
            "brandColor": null,
            "defaultPrompt": null,
        });
        for input in [json!({}), nulls.clone()] {
            let value: SkillInterface = serde_json::from_value(input).unwrap();
            assert_eq!(serde_json::to_value(value).unwrap(), nulls);
        }
    }
}

pub use protocol::protocol::SkillDependencies;
pub use protocol::protocol::SkillToolDependency;

#[cfg(test)]
mod skill_dependencies_tests {
    use super::SkillDependencies;
    use super::SkillToolDependency;

    #[test]
    fn skill_dependencies_old_paths_preserve_core_identity_and_eq() {
        fn require_eq<T: Eq>(value: T) -> T {
            value
        }
        let old_tool = SkillToolDependency {
            r#type: "env_var".to_string(),
            value: "TOKEN".to_string(),
            description: None,
            transport: None,
            command: None,
            url: None,
        };
        let core_tool: protocol::protocol::SkillToolDependency = require_eq(old_tool);
        let old_dependencies = SkillDependencies {
            tools: vec![core_tool],
        };
        let core_dependencies: protocol::protocol::SkillDependencies = require_eq(old_dependencies);
        let old_again: SkillDependencies = core_dependencies;
        let old_tool_again: SkillToolDependency = old_again.tools.into_iter().next().unwrap();
        assert_eq!(old_tool_again.value, "TOKEN");
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillError {
    pub path: AbsolutePathBuf,
    pub message: String,
}

/// File-system path watched for skill changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkillWatchPath {
    pub path: PathBuf,
    pub recursive: bool,
}

#[derive(Debug, Clone, Default)]
pub struct SkillLoadOutcome {
    pub skills: Vec<SkillMetadata>,
    pub errors: Vec<SkillError>,
    pub disabled_paths: HashSet<AbsolutePathBuf>,
    pub(crate) skill_roots: Vec<AbsolutePathBuf>,
    pub(crate) skill_root_by_path: Arc<HashMap<AbsolutePathBuf, AbsolutePathBuf>>,
    pub(crate) file_systems_by_skill_path: SkillFileSystemsByPath,
    pub(crate) implicit_skills_by_scripts_dir: Arc<HashMap<AbsolutePathBuf, SkillMetadata>>,
    pub(crate) implicit_skills_by_doc_path: Arc<HashMap<AbsolutePathBuf, SkillMetadata>>,
    pub(crate) implicit_skills_by_root_dir: Arc<HashMap<AbsolutePathBuf, SkillMetadata>>,
}

impl SkillLoadOutcome {
    pub fn is_skill_enabled(&self, skill: &SkillMetadata) -> bool {
        !self.disabled_paths.contains(&skill.path_to_skills_md)
    }

    pub fn is_skill_allowed_for_implicit_invocation(&self, skill: &SkillMetadata) -> bool {
        self.is_skill_enabled(skill) && skill.allow_implicit_invocation()
    }

    pub fn allowed_skills_for_implicit_invocation(&self) -> Vec<SkillMetadata> {
        self.skills
            .iter()
            .filter(|skill| self.is_skill_allowed_for_implicit_invocation(skill))
            .cloned()
            .collect()
    }

    pub fn skills_with_enabled(&self) -> impl Iterator<Item = (&SkillMetadata, bool)> {
        self.skills
            .iter()
            .map(|skill| (skill, self.is_skill_enabled(skill)))
    }

    pub fn set_load_context(
        &mut self,
        skill_roots: Vec<AbsolutePathBuf>,
        skill_root_by_path: HashMap<AbsolutePathBuf, AbsolutePathBuf>,
        file_systems_by_skill_path: HashMap<AbsolutePathBuf, Arc<dyn ExecutorFileSystem>>,
    ) {
        self.skill_roots = skill_roots;
        self.skill_root_by_path = Arc::new(skill_root_by_path);
        self.file_systems_by_skill_path = SkillFileSystemsByPath::new(file_systems_by_skill_path);
    }

    /// Roots this outcome was loaded from.
    ///
    /// Exposed so a cache owner can tell which entries a given root set could
    /// have affected, instead of invalidating unrelated cached loads.
    pub fn skill_roots(&self) -> &[AbsolutePathBuf] {
        &self.skill_roots
    }

    pub fn set_implicit_skill_indexes(
        &mut self,
        by_scripts_dir: HashMap<AbsolutePathBuf, SkillMetadata>,
        by_doc_path: HashMap<AbsolutePathBuf, SkillMetadata>,
        by_root_dir: HashMap<AbsolutePathBuf, SkillMetadata>,
    ) {
        self.implicit_skills_by_scripts_dir = Arc::new(by_scripts_dir);
        self.implicit_skills_by_doc_path = Arc::new(by_doc_path);
        self.implicit_skills_by_root_dir = Arc::new(by_root_dir);
    }

    pub(crate) fn file_system_for_skill(
        &self,
        skill: &SkillMetadata,
    ) -> Option<Arc<dyn ExecutorFileSystem>> {
        self.file_systems_by_skill_path
            .get(&skill.path_to_skills_md)
    }
}

#[derive(Clone, Default)]
pub(crate) struct SkillFileSystemsByPath {
    values: Arc<HashMap<AbsolutePathBuf, Arc<dyn ExecutorFileSystem>>>,
}

impl SkillFileSystemsByPath {
    pub(crate) fn new(values: HashMap<AbsolutePathBuf, Arc<dyn ExecutorFileSystem>>) -> Self {
        Self {
            values: Arc::new(values),
        }
    }

    fn get(&self, path: &AbsolutePathBuf) -> Option<Arc<dyn ExecutorFileSystem>> {
        self.values.get(path).map(Arc::clone)
    }

    fn retain_paths(&mut self, paths: &HashSet<AbsolutePathBuf>) {
        self.values = Arc::new(
            self.values
                .iter()
                .filter(|(path, _)| paths.contains(*path))
                .map(|(path, fs)| (path.clone(), Arc::clone(fs)))
                .collect(),
        );
    }
}

impl fmt::Debug for SkillFileSystemsByPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SkillFileSystemsByPath")
            .field("len", &self.values.len())
            .finish()
    }
}

pub fn filter_skill_load_outcome_for_product(
    mut outcome: SkillLoadOutcome,
    restriction_product: Option<Product>,
) -> SkillLoadOutcome {
    outcome
        .skills
        .retain(|skill| skill.matches_product_restriction_for_product(restriction_product));
    let retained_paths: HashSet<AbsolutePathBuf> = outcome
        .skills
        .iter()
        .map(|skill| skill.path_to_skills_md.clone())
        .collect();
    outcome
        .file_systems_by_skill_path
        .retain_paths(&retained_paths);
    outcome.skill_root_by_path = Arc::new(
        outcome
            .skill_root_by_path
            .iter()
            .filter(|(path, _)| retained_paths.contains(*path))
            .map(|(path, root)| (path.clone(), root.clone()))
            .collect(),
    );
    let retained_roots: HashSet<AbsolutePathBuf> =
        outcome.skill_root_by_path.values().cloned().collect();
    outcome
        .skill_roots
        .retain(|root| retained_roots.contains(root));
    outcome.implicit_skills_by_scripts_dir = Arc::new(
        outcome
            .implicit_skills_by_scripts_dir
            .iter()
            .filter(|(_, skill)| skill.matches_product_restriction_for_product(restriction_product))
            .map(|(path, skill)| (path.clone(), skill.clone()))
            .collect(),
    );
    outcome.implicit_skills_by_doc_path = Arc::new(
        outcome
            .implicit_skills_by_doc_path
            .iter()
            .filter(|(_, skill)| skill.matches_product_restriction_for_product(restriction_product))
            .map(|(path, skill)| (path.clone(), skill.clone()))
            .collect(),
    );
    outcome.implicit_skills_by_root_dir = Arc::new(
        outcome
            .implicit_skills_by_root_dir
            .iter()
            .filter(|(_, skill)| skill.matches_product_restriction_for_product(restriction_product))
            .map(|(path, skill)| (path.clone(), skill.clone()))
            .collect(),
    );
    outcome
}
