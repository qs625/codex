use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use codex_config_types::SkillsConfig;
use codex_file_system::ExecutorFileSystem;
use codex_utils_absolute_path::AbsolutePathBuf;
use plugin_service_api::PluginSkillRoot;

use crate::SkillConfigLayerStack;
use crate::SkillLoadOutcome;

pub type SkillServiceApiFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone)]
pub struct SkillsLoadInput {
    pub cwd: AbsolutePathBuf,
    pub effective_skill_roots: Vec<PluginSkillRoot>,
    pub config_layer_stack: SkillConfigLayerStack,
    pub bundled_skills_enabled: bool,
    pub allowlist_patterns: Option<Vec<String>>,
    /// Disk discovery without any cwd/repository/project candidates.
    pub include_project_sources: bool,
}

impl SkillsLoadInput {
    pub fn discovery_layer_stack(&self) -> std::borrow::Cow<'_, SkillConfigLayerStack> {
        if self.include_project_sources {
            std::borrow::Cow::Borrowed(&self.config_layer_stack)
        } else {
            std::borrow::Cow::Owned(SkillConfigLayerStack::new(self.config_layer_stack
                .get_layers(crate::SkillConfigLayerStackOrdering::LowestPrecedenceFirst, true)
                .into_iter().filter(|layer| !matches!(layer.name, codex_config_types::ConfigLayerSource::Project { .. }))
                .cloned().collect()))
        }
    }

    pub fn new(
        cwd: AbsolutePathBuf,
        effective_skill_roots: Vec<PluginSkillRoot>,
        config_layer_stack: SkillConfigLayerStack,
        bundled_skills_enabled: bool,
    ) -> Self {
        Self {
            cwd,
            effective_skill_roots,
            config_layer_stack,
            bundled_skills_enabled,
            allowlist_patterns: None,
            include_project_sources: true,
        }
    }

    pub fn with_allowlist_patterns(mut self, allowlist_patterns: Option<Vec<String>>) -> Self {
        self.allowlist_patterns = allowlist_patterns;
        self
    }
}

/// Host-provided runtime for loading and caching skills.
///
/// Implementations own filesystem discovery, bundled skill installation, config-rule evaluation,
/// and cache invalidation. Session/runtime crates should depend on this trait and the lightweight
/// skill context types instead of depending on the concrete loader implementation.
pub trait SkillServiceApi: Send + Sync {
    fn skills_for_config<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome>;

    fn skills_for_cwd<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        force_reload: bool,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome>;

    fn skill_root_paths_for_config<'a>(
        &'a self,
        input: &'a SkillsLoadInput,
        fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, Vec<AbsolutePathBuf>>;

    fn clear_cache(&self);

    /// Drop cached loads whose skill roots overlap any of `paths`.
    ///
    /// Used both when a thread attaches its skill watchers (paths are that
    /// thread's watch roots, which may have changed while it had no listener)
    /// and when a watch event fires (paths are the changed files). Only entries
    /// that actually read from an affected path are dropped, so a thread
    /// opening in one project no longer discards another project's cache.
    fn invalidate_skill_cache_for_paths(&self, paths: &[PathBuf]);
}

pub type SharedSkillServiceApi = Arc<dyn SkillServiceApi>;

pub struct DisabledSkillService;

impl SkillServiceApi for DisabledSkillService {
    fn skills_for_config<'a>(
        &'a self,
        _input: &'a SkillsLoadInput,
        _fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome> {
        Box::pin(async { SkillLoadOutcome::default() })
    }

    fn skills_for_cwd<'a>(
        &'a self,
        _input: &'a SkillsLoadInput,
        _force_reload: bool,
        _fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, SkillLoadOutcome> {
        Box::pin(async { SkillLoadOutcome::default() })
    }

    fn skill_root_paths_for_config<'a>(
        &'a self,
        _input: &'a SkillsLoadInput,
        _fs: Option<Arc<dyn ExecutorFileSystem>>,
    ) -> SkillServiceApiFuture<'a, Vec<AbsolutePathBuf>> {
        Box::pin(async { Vec::new() })
    }

    fn clear_cache(&self) {}

    fn invalidate_skill_cache_for_paths(&self, _paths: &[PathBuf]) {}
}

pub fn bundled_skills_enabled_from_stack(config_layer_stack: &SkillConfigLayerStack) -> bool {
    let effective_config = config_layer_stack.effective_config();
    let Some(skills_value) = effective_config
        .as_table()
        .and_then(|table| table.get("skills"))
    else {
        return true;
    };

    let skills: SkillsConfig = match skills_value.clone().try_into() {
        Ok(skills) => skills,
        Err(err) => {
            tracing::warn!("invalid skills config: {err}");
            return true;
        }
    };

    skills.bundled.unwrap_or_default().enabled
}
