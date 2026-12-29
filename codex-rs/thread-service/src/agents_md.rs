//! User instruction discovery and assembly for model-visible context.
//!
//! File-backed instructions are ordered as follows:
//! 1. The applicable AGENTS.md hierarchy, from project root to cwd.
//! 2. Direct ordinary files in `MORPHEUS_HOME/instructions`, sorted by path.
//! 3. Direct ordinary files in enabled project-layer `instructions`
//!    directories, in layer order and then sorted by path.
//! 4. Legacy `instruction_files`, followed by the restricted compatibility
//!    sources from disabled project layers.
//!
//! Canonical paths are deduplicated before all files share one byte budget.

use crate::config::Config;
use context_manager::ContextualUserFragment;
use context_manager::UserInstructions;
use features::Feature;
use file_system::ExecutorFileSystem;
use file_system::FileMetadata;
use file_system::ReadDirectoryEntry;
use utils_absolute_path::AbsolutePathBuf;
#[cfg(test)]
use exec_server_api::ExecEnvironment;
use std::collections::BTreeSet;
use std::collections::BTreeMap;
use std::io;
use std::sync::LazyLock;
use std::sync::Mutex;
use tracing::error;

pub(crate) const HIERARCHICAL_AGENTS_MESSAGE: &str =
    include_str!("../hierarchical_agents_message.md");

/// Default filename scanned for AGENTS.md instructions.
pub const DEFAULT_AGENTS_MD_FILENAME: &str = "AGENTS.md";
/// Preferred local override for AGENTS.md instructions.
pub const LOCAL_AGENTS_MD_FILENAME: &str = "AGENTS.override.md";
/// User-home instruction directory loaded from MORPHEUS_HOME.
pub const MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME: &str = "instructions";
/// Project instruction directory loaded from enabled project config layers.
pub const PROJECT_INSTRUCTIONS_DIR_NAME: &str = "instructions";

/// Separates independently supplied instruction text from discovered files.
const INSTRUCTION_SEPARATOR: &str = "\n\n--- instructions ---\n\n";

/// Resolves configured instruction files into model-visible user instructions
/// and source paths.
pub struct AgentsMdManager<'a> {
    config: &'a Config,
}

#[derive(Clone, Debug, Default)]
struct InstructionFileAssembly {
    contents: Option<String>,
    loaded_sources: Vec<AbsolutePathBuf>,
    parts: Vec<String>,
}

const INSTRUCTION_ASSEMBLY_CACHE_CAPACITY: usize = 64;
const INSTRUCTION_DISCOVERY_CACHE_CAPACITY: usize = 64;

trait HasCacheNamespace {
    fn cache_namespace(&self) -> &'static str;
}

struct InstructionCache<Key, Value>
where
    Key: Ord + Clone + HasCacheNamespace,
{
    buckets: BTreeMap<&'static str, BTreeMap<Key, (u64, Value)>>,
    next_generation: u64,
}

impl<Key, Value> InstructionCache<Key, Value>
where
    Key: Ord + Clone + HasCacheNamespace,
{
    fn new() -> Self {
        Self {
            buckets: BTreeMap::new(),
            next_generation: 0,
        }
    }

    fn get(&self, key: &Key) -> Option<&Value> {
        self.buckets
            .get(key.cache_namespace())?
            .get(key)
            .map(|(_, value)| value)
    }

    fn insert(&mut self, key: Key, value: Value, capacity: usize) {
        let generation = self.next_generation;
        self.next_generation = self.next_generation.wrapping_add(1);
        let bucket = self.buckets.entry(key.cache_namespace()).or_default();
        if !bucket.contains_key(&key) && bucket.len() >= capacity {
            if let Some(oldest_key) = bucket
                .iter()
                .min_by_key(|(_, (entry_generation, _))| *entry_generation)
                .map(|(key, _)| key.clone())
            {
                bucket.remove(&oldest_key);
            }
        }
        bucket.insert(key, (generation, value));
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.buckets.values().map(BTreeMap::len).sum()
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct InstructionCacheKey {
    cache_namespace: &'static str,
    config: InstructionConfigKey,
    files: Vec<InstructionFileIdentity>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct InstructionDiscoveryCacheKey {
    cache_namespace: &'static str,
    config: InstructionConfigKey,
}

impl HasCacheNamespace for InstructionCacheKey {
    fn cache_namespace(&self) -> &'static str {
        self.cache_namespace
    }
}

impl HasCacheNamespace for InstructionDiscoveryCacheKey {
    fn cache_namespace(&self) -> &'static str {
        self.cache_namespace
    }
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct InstructionConfigKey {
    cwd: AbsolutePathBuf,
    codex_home: AbsolutePathBuf,
    project_doc_max_bytes: usize,
    project_doc_fallback_filenames: Vec<String>,
    instruction_files: Vec<AbsolutePathBuf>,
    project_root_markers: Vec<String>,
    layers: Vec<InstructionLayerKey>,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct InstructionLayerKey {
    name: String,
    version: String,
    disabled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Ord, PartialOrd)]
struct InstructionFileIdentity {
    path: AbsolutePathBuf,
    canonical_path: AbsolutePathBuf,
    size_bytes: u64,
    modified_at_ms: i64,
    modified_at_ns: u64,
    created_at_ms: i64,
    is_symlink: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct InstructionCandidate {
    path: AbsolutePathBuf,
    canonical_path: AbsolutePathBuf,
    metadata: Option<FileMetadata>,
    reject_symlink: bool,
    was_symlink: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum InstructionWatch {
    Directory {
        metadata: Option<FileMetadata>,
        entries: Option<BTreeSet<String>>,
    },
    Metadata(Option<FileMetadata>),
    Exists(bool),
}

#[derive(Clone, Debug)]
struct InstructionDiscovery {
    candidates: Vec<InstructionCandidate>,
    watches: std::collections::BTreeMap<AbsolutePathBuf, InstructionWatch>,
    cacheable: bool,
}

impl Default for InstructionDiscovery {
    fn default() -> Self {
        Self::new()
    }
}

impl InstructionDiscovery {
    fn new() -> Self {
        Self {
            candidates: Vec::new(),
            watches: std::collections::BTreeMap::new(),
            cacheable: true,
        }
    }

    fn extend(&mut self, other: Self) {
        self.candidates.extend(other.candidates);
        self.watches.extend(other.watches);
        self.cacheable &= other.cacheable;
    }

    fn mark_uncacheable(&mut self) {
        self.cacheable = false;
    }

    fn into_cache_entry(mut self) -> Self {
        for candidate in &mut self.candidates {
            candidate.metadata = None;
        }
        self
    }
}

static INSTRUCTION_ASSEMBLY_CACHE: LazyLock<
    Mutex<InstructionCache<InstructionCacheKey, InstructionFileAssembly>>,
> = LazyLock::new(|| Mutex::new(InstructionCache::new()));
static INSTRUCTION_DISCOVERY_CACHE: LazyLock<
    Mutex<InstructionCache<InstructionDiscoveryCacheKey, InstructionDiscovery>>,
> = LazyLock::new(|| Mutex::new(InstructionCache::new()));

/// One assembly with a compatibility projection and a file-granular diff baseline.
/// Restored sections are opaque: historical wrappers are never parsed for sources.
#[derive(Clone, Debug)]
pub(crate) struct UserInstructionsAssembly {
    combined: Option<String>,
    sections: InstructionSections,
}

#[derive(Clone, Debug)]
enum InstructionSections {
    Fresh(Vec<String>),
    Restored(Option<Vec<String>>),
}

impl UserInstructionsAssembly {
    pub(crate) fn restored(combined: Option<String>, sections: Option<Vec<String>>) -> Self {
        Self {
            combined,
            sections: InstructionSections::Restored(sections),
        }
    }

    pub(crate) fn combined(&self) -> Option<String> {
        self.combined.clone()
    }

    pub(crate) fn render_sections(&self, directory: &str) -> Vec<String> {
        let render = |text: &str| {
            UserInstructions {
                directory: directory.to_string(),
                text: text.to_string(),
            }
            .render()
        };
        match &self.sections {
            InstructionSections::Fresh(parts) => parts.iter().map(|text| render(text)).collect(),
            InstructionSections::Restored(Some(sections)) => sections.clone(),
            InstructionSections::Restored(None) => {
                self.combined.as_deref().map(render).into_iter().collect()
            }
        }
    }
}

impl<'a> AgentsMdManager<'a> {
    pub fn new(config: &'a Config) -> Self {
        Self { config }
    }

    /// Test-only wrapper that preserves the historical "no environment"
    /// boundary for callers that intentionally model its absence.
    #[cfg(test)]
    pub(crate) async fn user_instructions(
        &self,
        environment: Option<&dyn ExecEnvironment>,
    ) -> Option<String> {
        let fs = environment?.get_filesystem();
        self.user_instructions_with_fs(fs.as_ref()).await
    }

    #[cfg(test)]
    pub(crate) async fn user_instructions_with_fs(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> Option<String> {
        match self.try_user_instructions_with_fs(fs).await {
            Ok(instructions) => instructions,
            Err(e) => {
                error!("error trying to assemble instruction files: {e:#}");
                self.render_user_instructions(None)
            }
        }
    }

    #[cfg(test)]
    pub(crate) async fn try_user_instructions_with_fs(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<Option<String>> {
        Ok(self
            .try_user_instruction_assembly_with_fs(fs)
            .await?
            .combined())
    }

    pub(crate) async fn user_instruction_assembly_with_fs(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> UserInstructionsAssembly {
        match self.try_user_instruction_assembly_with_fs(fs).await {
            Ok(assembly) => assembly,
            Err(err) => {
                error!("error trying to assemble instruction files: {err:#}");
                self.render_assembly(InstructionFileAssembly::default())
            }
        }
    }

    pub(crate) async fn try_user_instruction_assembly_with_fs(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<UserInstructionsAssembly> {
        Ok(self.render_assembly(self.assemble_instruction_files_cached(fs).await?))
    }

    fn render_assembly(&self, assembly: InstructionFileAssembly) -> UserInstructionsAssembly {
        let combined = self.render_user_instructions(assembly.contents);
        let mut parts = Vec::new();
        if let Some(instructions) = &self.config.user_instructions {
            if !instructions.is_empty() {
                parts.push(instructions.clone());
            }
        }
        parts.extend(assembly.parts);
        if self.config.features.enabled(Feature::ChildAgentsMd) {
            parts.push(HIERARCHICAL_AGENTS_MESSAGE.to_string());
        }
        UserInstructionsAssembly {
            combined,
            sections: InstructionSections::Fresh(parts),
        }
    }

    fn render_user_instructions(&self, file_instructions: Option<String>) -> Option<String> {
        let mut output = String::new();

        if let Some(instructions) = self.config.user_instructions.clone() {
            output.push_str(&instructions);
        }

        if let Some(docs) = file_instructions {
            if !output.is_empty() {
                output.push_str(INSTRUCTION_SEPARATOR);
            }
            output.push_str(&docs);
        }

        if self.config.features.enabled(Feature::ChildAgentsMd) {
            if !output.is_empty() {
                output.push_str("\n\n");
            }
            output.push_str(HIERARCHICAL_AGENTS_MESSAGE);
        }

        if !output.is_empty() {
            Some(output)
        } else {
            None
        }
    }

    /// Returns the source files that contributed model-visible instruction
    /// content, in the same order as the assembled content.
    pub async fn instruction_sources(&self, fs: &dyn ExecutorFileSystem) -> Vec<AbsolutePathBuf> {
        match self.assemble_instruction_files_cached(fs).await {
            Ok(assembly) => assembly.loaded_sources,
            Err(err) => {
                tracing::warn!(error = %err, "failed to assemble instruction sources");
                Vec::new()
            }
        }
    }

    async fn instruction_candidates(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<InstructionDiscovery> {
        let config = self.instruction_config_key();
        let cache_namespace = fs.cache_namespace();
        if let Some(cache_namespace) = cache_namespace {
            let key = InstructionDiscoveryCacheKey {
                cache_namespace,
                config: config.clone(),
            };
            let cached = INSTRUCTION_DISCOVERY_CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                .filter(|discovery| discovery.cacheable)
                .cloned();
            if let Some(discovery) = cached {
                if self.discovery_watches_are_current(fs, &discovery).await {
                    if let Some(discovery) = Self::refresh_discovery_metadata(fs, discovery).await
                    {
                        return Ok(discovery);
                    }
                }
            }
        }

        let mut discovery = self.agents_md_sources(fs).await?;
        discovery.extend(
            Self::instruction_dir_sources(
                fs,
                self.config
                    .codex_home
                    .join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME),
            )
            .await?,
        );
        discovery.extend(self.project_instruction_sources(fs).await?);
        discovery.extend(self.configured_instruction_sources(fs).await?);
        discovery.extend(self.disabled_project_instruction_sources());
        discovery = Self::deduplicate_discovery(discovery);

        if let (Some(cache_namespace), true) = (cache_namespace, discovery.cacheable) {
            let key = InstructionDiscoveryCacheKey {
                cache_namespace,
                config,
            };
            let mut cache = INSTRUCTION_DISCOVERY_CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.insert(
                key,
                discovery.clone().into_cache_entry(),
                INSTRUCTION_DISCOVERY_CACHE_CAPACITY,
            );
        }
        Ok(discovery)
    }

    async fn project_instruction_sources(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<InstructionDiscovery> {
        let mut discovery = InstructionDiscovery::default();
        for layer in self.config.config_layer_stack.get_layers(
            config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ false,
        ) {
            let config_types::ConfigLayerSource::Project { dot_codex_folder } = &layer.name
            else {
                continue;
            };
            discovery.extend(
                Self::instruction_dir_sources(
                    fs,
                    dot_codex_folder.join(PROJECT_INSTRUCTIONS_DIR_NAME),
                )
                .await?,
            );
        }
        Ok(discovery)
    }

    fn disabled_project_instruction_sources(&self) -> InstructionDiscovery {
        let mut discovery = InstructionDiscovery::default();
        for layer in self.config.config_layer_stack.get_layers(
            config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        ) {
            let config_types::ConfigLayerSource::Project { dot_codex_folder } = &layer.name
            else {
                continue;
            };
            if layer.disabled_reason.is_none() {
                continue;
            }
            discovery.mark_uncacheable();

            let Some(project_root) = dot_codex_folder.parent() else {
                continue;
            };
            let Ok(project_root) = std::fs::canonicalize(project_root) else {
                continue;
            };

            for path in disabled_layer_instruction_paths(&layer.config) {
                // Disabled project layers still surface UI metadata, but they do
                // not participate in effective config. Only recover repo-local
                // instruction files here so initial context can show checked-in
                // docs without allowing arbitrary out-of-repo file reads.
                let disabled_path =
                    resolve_project_relative_path(path.as_path(), project_root.as_path());
                let Some(canonical_path) =
                    canonical_repo_local_path(disabled_path.as_path(), project_root.as_path())
                else {
                    continue;
                };
                let Ok(canonical_path) = AbsolutePathBuf::try_from(canonical_path) else {
                    continue;
                };
                discovery.candidates.push(InstructionCandidate {
                    path: canonical_path.clone(),
                    canonical_path,
                    metadata: None,
                    reject_symlink: false,
                    was_symlink: false,
                });
            }
        }
        discovery
    }

    /// User-only disk discovery; does not resolve cwd or repository candidates.
    pub async fn user_instruction_sources(
        fs: &dyn ExecutorFileSystem,
        home: &AbsolutePathBuf,
        configured: &[AbsolutePathBuf],
    ) -> io::Result<Vec<AbsolutePathBuf>> {
        let discovery =
            Self::instruction_dir_sources(fs, home.join(MORPHEUS_HOME_INSTRUCTIONS_DIR_NAME))
                .await?;
        let mut sources = discovery
            .candidates
            .into_iter()
            .map(|candidate| candidate.path)
            .collect::<Vec<_>>();
        for path in configured {
            match fs.get_metadata(path, None).await {
                Ok(metadata) if metadata.is_file => {
                    if !sources.contains(path) {
                        sources.push(path.clone());
                    }
                }
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(sources)
    }

    async fn instruction_dir_sources(
        fs: &dyn ExecutorFileSystem,
        instructions_dir: AbsolutePathBuf,
    ) -> io::Result<InstructionDiscovery> {
        let mut discovery = InstructionDiscovery::new();
        let entries = match fs.read_directory(&instructions_dir, /*sandbox*/ None).await {
            Ok(entries) => entries,
            // This directory is optional: an install that never created it is
            // the normal case, so a missing directory is not a failure.
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                discovery.watches.insert(
                    instructions_dir,
                    InstructionWatch::Directory {
                        metadata: None,
                        entries: None,
                    },
                );
                return Ok(discovery);
            }
            Err(err) => {
                tracing::warn!(
                    path = %instructions_dir.display(),
                    error = %err,
                    "failed to enumerate optional instruction directory; skipping"
                );
                discovery.mark_uncacheable();
                return Ok(discovery);
            }
        };
        let (directory_metadata, cacheable) = Self::path_metadata(fs, &instructions_dir).await;
        if !cacheable {
            discovery.mark_uncacheable();
        }
        let entry_names = entries
            .iter()
            .map(|entry| entry.file_name.clone())
            .collect::<BTreeSet<_>>();
        discovery.watches.insert(
            instructions_dir.clone(),
            InstructionWatch::Directory {
                metadata: directory_metadata,
                entries: Some(entry_names),
            },
        );
        for entry in entries {
            if entry.file_name.is_empty() || entry.file_name.starts_with('.') || !entry.is_file {
                continue;
            }
            let path = instructions_dir.join(&entry.file_name);
            let (metadata, canonical_path) =
                match fs.get_metadata_and_identity(&path, /*sandbox*/ None).await {
                Ok((metadata, canonical_path)) => (metadata, canonical_path),
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => {
                    tracing::warn!(
                        path = %path.display(),
                        error = %err,
                        "failed to inspect optional instruction file; skipping"
                    );
                    continue;
                }
            };
            if !metadata.is_file || metadata.is_symlink {
                continue;
            }
            discovery.candidates.push(InstructionCandidate {
                path,
                canonical_path,
                metadata: Some(metadata),
                reject_symlink: true,
                was_symlink: false,
            });
        }
        discovery.candidates.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(discovery)
    }

    async fn agents_md_sources(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<InstructionDiscovery> {
        if self.config.project_doc_max_bytes == 0 {
            return Ok(InstructionDiscovery::default());
        }

        let cwd = self.config.cwd.clone();
        let project_root_markers = self.project_root_markers();

        let mut project_root = None;
        let mut discovery = InstructionDiscovery::new();
        if !project_root_markers.is_empty() {
            'ancestors: for ancestor in cwd.ancestors() {
                for marker in &project_root_markers {
                    let marker_path = ancestor.join(marker);
                    match fs
                        .get_metadata(&marker_path, /*sandbox*/ None)
                        .await
                    {
                        Ok(_) => {
                            discovery
                                .watches
                                .insert(marker_path, InstructionWatch::Exists(true));
                            project_root = Some(ancestor.clone());
                            break 'ancestors;
                        }
                        Err(err) if err.kind() == io::ErrorKind::NotFound => {
                            discovery
                                .watches
                                .insert(marker_path, InstructionWatch::Exists(false));
                        }
                        Err(err) => {
                            tracing::warn!(
                                path = %ancestor.join(marker).display(),
                                error = %err,
                                "failed to inspect project root marker; continuing discovery"
                            );
                            discovery.mark_uncacheable();
                        }
                    }
                }
            }
        }

        let search_dirs = if let Some(project_root) = project_root {
            let mut dirs = Vec::new();
            let mut cursor = cwd;
            loop {
                dirs.push(cursor.clone());
                if cursor == project_root {
                    break;
                }
                let Some(parent) = cursor.parent() else {
                    break;
                };
                cursor = parent;
            }
            dirs.reverse();
            dirs
        } else {
            vec![cwd]
        };

        let candidate_filenames = self.agents_md_candidate_filenames();
        for directory in search_dirs {
            for filename in &candidate_filenames {
                let candidate = directory.join(filename);
                match fs.get_metadata_and_identity(&candidate, /*sandbox*/ None).await {
                    Ok((metadata, canonical_path)) if metadata.is_file => {
                        discovery.candidates.push(InstructionCandidate {
                            path: candidate,
                            canonical_path,
                            reject_symlink: false,
                            was_symlink: metadata.is_symlink,
                            metadata: Some(metadata),
                        });
                        break;
                    }
                    Ok((_, _)) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                    Err(err) => return Err(err),
                }
            }
            let (directory_entries, entries_cacheable) =
                Self::path_directory_entries(fs, &directory).await;
            if !entries_cacheable {
                discovery.mark_uncacheable();
            }
            let (directory_metadata, metadata_cacheable) =
                Self::path_metadata(fs, &directory).await;
            if !metadata_cacheable {
                discovery.mark_uncacheable();
            }
            discovery.watches.insert(
                directory,
                InstructionWatch::Directory {
                    metadata: directory_metadata,
                    entries: directory_entries,
                },
            );
        }
        Ok(discovery)
    }

    async fn configured_instruction_sources(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<InstructionDiscovery> {
        let mut discovery = InstructionDiscovery::new();
        for path in &self.config.instruction_files {
            match fs.get_metadata_and_identity(path, /*sandbox*/ None).await {
                Ok((metadata, canonical_path)) if metadata.is_file => {
                    discovery.candidates.push(InstructionCandidate {
                        path: path.clone(),
                        canonical_path,
                        reject_symlink: false,
                        was_symlink: metadata.is_symlink,
                        metadata: Some(metadata),
                    });
                }
                Ok((metadata, _)) => {
                    discovery
                        .watches
                        .insert(path.clone(), InstructionWatch::Metadata(Some(metadata)));
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    discovery
                        .watches
                        .insert(path.clone(), InstructionWatch::Metadata(None));
                }
                Err(err) => return Err(err),
            }
        }
        Ok(discovery)
    }

    async fn path_metadata(
        fs: &dyn ExecutorFileSystem,
        path: &AbsolutePathBuf,
    ) -> (Option<FileMetadata>, bool) {
        match fs.get_metadata(path, /*sandbox*/ None).await {
            Ok(metadata) => (Some(metadata), true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (None, true),
            Err(_) => (None, false),
        }
    }

    async fn path_directory_entries(
        fs: &dyn ExecutorFileSystem,
        path: &AbsolutePathBuf,
    ) -> (Option<BTreeSet<String>>, bool) {
        match fs.read_directory(path, /*sandbox*/ None).await {
            Ok(entries) => (Some(Self::directory_entry_names(entries)), true),
            Err(err) if err.kind() == io::ErrorKind::NotFound => (None, true),
            Err(_) => (None, false),
        }
    }

    fn directory_entry_names(entries: Vec<ReadDirectoryEntry>) -> BTreeSet<String> {
        entries
            .into_iter()
            .map(|entry| entry.file_name)
            .collect()
    }

    async fn discovery_watches_are_current(
        &self,
        fs: &dyn ExecutorFileSystem,
        discovery: &InstructionDiscovery,
    ) -> bool {
        for (path, expected) in &discovery.watches {
            match expected {
                InstructionWatch::Directory {
                    metadata,
                    entries,
                } => {
                    let actual_metadata = match fs.get_metadata(path, /*sandbox*/ None).await {
                        Ok(metadata) => Some(metadata),
                        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                        Err(_) => return false,
                    };
                    if &actual_metadata != metadata {
                        return false;
                    }
                    let actual_entries = match fs.read_directory(path, /*sandbox*/ None).await {
                        Ok(entries) => Some(Self::directory_entry_names(entries)),
                        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                        Err(_) => return false,
                    };
                    if &actual_entries != entries {
                        return false;
                    }
                }
                InstructionWatch::Metadata(expected_metadata) => {
                    let actual = match fs.get_metadata(path, /*sandbox*/ None).await {
                        Ok(metadata) => Some(metadata),
                        Err(err) if err.kind() == io::ErrorKind::NotFound => None,
                        Err(_) => return false,
                    };
                    if &actual != expected_metadata {
                        return false;
                    }
                }
                InstructionWatch::Exists(expected_exists) => {
                    let actual_exists = match fs.get_metadata(path, /*sandbox*/ None).await {
                        Ok(_) => true,
                        Err(err) if err.kind() == io::ErrorKind::NotFound => false,
                        Err(_) => return false,
                    };
                    if actual_exists != *expected_exists {
                        return false;
                    }
                }
            }
        }
        true
    }

    async fn refresh_discovery_metadata(
        fs: &dyn ExecutorFileSystem,
        mut discovery: InstructionDiscovery,
    ) -> Option<InstructionDiscovery> {
        for candidate in &mut discovery.candidates {
            let metadata = match fs.get_metadata(&candidate.path, /*sandbox*/ None).await {
                Ok(metadata) => metadata,
                Err(_) => return None,
            };
            if !metadata.is_file || (candidate.reject_symlink && metadata.is_symlink) {
                return None;
            }
            if candidate.was_symlink || metadata.is_symlink {
                let (refreshed_metadata, canonical_path) = match fs
                    .get_metadata_and_identity(&candidate.path, /*sandbox*/ None)
                    .await
                {
                    Ok(result) => result,
                    Err(_) => return None,
                };
                candidate.was_symlink = refreshed_metadata.is_symlink;
                candidate.metadata = Some(refreshed_metadata);
                candidate.canonical_path = canonical_path;
                continue;
            }
            candidate.metadata = Some(metadata);
        }
        if discovery
            .candidates
            .iter()
            .any(|candidate| candidate.metadata.is_none())
        {
            return None;
        }
        Some(discovery)
    }

    fn deduplicate_discovery(mut discovery: InstructionDiscovery) -> InstructionDiscovery {
        let mut seen = BTreeSet::new();
        discovery
            .candidates
            .retain(|candidate| seen.insert(candidate.canonical_path.clone()));
        discovery
    }

    fn agents_md_candidate_filenames(&self) -> Vec<&str> {
        let mut names = Vec::with_capacity(2 + self.config.project_doc_fallback_filenames.len());
        names.push(LOCAL_AGENTS_MD_FILENAME);
        names.push(DEFAULT_AGENTS_MD_FILENAME);
        for candidate in &self.config.project_doc_fallback_filenames {
            let candidate = candidate.as_str();
            if is_safe_instruction_filename(candidate) && !names.contains(&candidate) {
                names.push(candidate);
            }
        }
        names
    }

    async fn assemble_instruction_files_cached(
        &self,
        fs: &dyn ExecutorFileSystem,
    ) -> io::Result<InstructionFileAssembly> {
        let max_total = self.config.project_doc_max_bytes;
        if max_total == 0 {
            return Ok(InstructionFileAssembly::default());
        }

        let instruction_files = self.instruction_candidates(fs).await?;
        let Some(cache_namespace) = fs.cache_namespace() else {
            return self
                .assemble_instruction_files_from_candidates(fs, &instruction_files, max_total)
                .await;
        };
        let Some(file_identities) =
            Self::instruction_file_identities(fs, &instruction_files).await
        else {
            return self
                .assemble_instruction_files_from_candidates(fs, &instruction_files, max_total)
                .await;
        };

        let key = InstructionCacheKey {
            cache_namespace,
            config: self.instruction_config_key(),
            files: file_identities,
        };
        {
            let cache = INSTRUCTION_ASSEMBLY_CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(assembly) = cache.get(&key) {
                return Ok(assembly.clone());
            }
        }

        let assembly = self
            .assemble_instruction_files_from_candidates(fs, &instruction_files, max_total)
            .await?;
        {
            let mut cache = INSTRUCTION_ASSEMBLY_CACHE
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            cache.insert(key, assembly.clone(), INSTRUCTION_ASSEMBLY_CACHE_CAPACITY);
        }
        Ok(assembly)
    }

    fn instruction_config_key(&self) -> InstructionConfigKey {
        let mut layers = Vec::new();
        for layer in self.config.config_layer_stack.get_layers(
            config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ true,
        ) {
            layers.push(InstructionLayerKey {
                name: serde_json::to_string(&layer.name).unwrap_or_default(),
                version: layer.version.clone(),
                disabled: layer.is_disabled(),
            });
        }

        InstructionConfigKey {
            cwd: self.config.cwd.clone(),
            codex_home: self.config.codex_home.clone(),
            project_doc_max_bytes: self.config.project_doc_max_bytes,
            project_doc_fallback_filenames: self.config.project_doc_fallback_filenames.clone(),
            instruction_files: self.config.instruction_files.clone(),
            project_root_markers: self.project_root_markers(),
            layers,
        }
    }

    fn project_root_markers(&self) -> Vec<String> {
        let mut merged = toml::Value::Table(toml::map::Map::new());
        for layer in self.config.config_layer_stack.get_layers(
            config_service::ConfigLayerStackOrdering::LowestPrecedenceFirst,
            /*include_disabled*/ false,
        ) {
            if matches!(&layer.name, config_types::ConfigLayerSource::Project { .. }) {
                continue;
            }
            config_service::merge_toml_values(&mut merged, &layer.config);
        }
        match config_service::project_root_markers_from_config(&merged) {
            Ok(Some(markers)) => markers,
            Ok(None) => config_service::default_project_root_markers(),
            Err(err) => {
                tracing::warn!("invalid project_root_markers: {err}");
                config_service::default_project_root_markers()
            }
        }
    }

    async fn instruction_file_identities(
        fs: &dyn ExecutorFileSystem,
        discovery: &InstructionDiscovery,
    ) -> Option<Vec<InstructionFileIdentity>> {
        let mut identities = Vec::with_capacity(discovery.candidates.len());
        for candidate in &discovery.candidates {
            let metadata = if let Some(metadata) = &candidate.metadata {
                metadata.clone()
            } else {
                match fs.get_metadata(&candidate.path, /*sandbox*/ None).await {
                    Ok(metadata) if metadata.is_file => metadata,
                    Ok(_) => continue,
                    Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                    Err(_) => return None,
                }
            };
            identities.push(Self::file_identity(
                &candidate.path,
                candidate.canonical_path.clone(),
                metadata,
            ));
        }
        Some(identities)
    }

    fn file_identity(
        path: &AbsolutePathBuf,
        canonical_path: AbsolutePathBuf,
        metadata: FileMetadata,
    ) -> InstructionFileIdentity {
        InstructionFileIdentity {
            path: path.clone(),
            canonical_path,
            size_bytes: metadata.size_bytes,
            modified_at_ms: metadata.modified_at_ms,
            modified_at_ns: metadata.modified_at_ns,
            created_at_ms: metadata.created_at_ms,
            is_symlink: metadata.is_symlink,
        }
    }

    async fn assemble_instruction_files_from_candidates(
        &self,
        fs: &dyn ExecutorFileSystem,
        discovery: &InstructionDiscovery,
        max_total: usize,
    ) -> io::Result<InstructionFileAssembly> {
        let mut remaining: u64 = max_total as u64;
        let mut parts = Vec::new();
        let mut loaded_sources = Vec::new();
        let mut source_parts = Vec::new();

        for candidate in &discovery.candidates {
            let path = &candidate.path;
            if remaining == 0 {
                break;
            }

            if let Some(metadata) = &candidate.metadata {
                if !metadata.is_file {
                    continue;
                }
            } else {
                match fs.get_metadata(path, /*sandbox*/ None).await {
                    Ok(metadata) if !metadata.is_file => continue,
                    Ok(_) => {}
                    Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                    Err(err) => return Err(err),
                }
            }

            let data = match fs.read_file(path, /*sandbox*/ None).await {
                Ok(data) => data,
                Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
                Err(err) => return Err(err),
            };
            let mut text = String::from_utf8_lossy(&data).to_string();
            let truncated = truncate_instruction_text(&mut text, remaining as usize, path);
            if truncated {
                tracing::warn!(
                    "Instruction file `{}` exceeds remaining budget ({} bytes) - truncating.",
                    path.display(),
                    remaining,
                );
            }

            if !text.trim().is_empty() {
                remaining = remaining.saturating_sub(text.len() as u64);
                source_parts.push(text.clone());
                parts.push(text);
                loaded_sources.push(path.clone());
            }
        }

        Ok(InstructionFileAssembly {
            contents: (!parts.is_empty()).then(|| parts.join("\n\n")),
            loaded_sources,
            parts: source_parts,
        })
    }
}

fn is_safe_instruction_filename(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate != "."
        && candidate != ".."
        && !candidate
            .chars()
            .any(|character| matches!(character, '\0' | '/' | '\\' | ':'))
}

fn canonical_repo_local_path(
    path: &std::path::Path,
    canonical_project_root: &std::path::Path,
) -> Option<std::path::PathBuf> {
    let canonical_path = std::fs::canonicalize(path).ok()?;
    canonical_path
        .starts_with(canonical_project_root)
        .then_some(canonical_path)
}

fn resolve_project_relative_path(
    path: &std::path::Path,
    project_root: &std::path::Path,
) -> std::path::PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_root.join(path)
    }
}

/// Truncate one instruction file's text to the remaining byte budget and, when
/// there is room, append a model-visible notice so the agent knows instructions
/// were dropped. The notice is reserved inside the budget, so the result never
/// exceeds `budget`. Returns whether truncation happened.
///
/// The cut is made on a char boundary so a multi-byte character is never split.
fn truncate_instruction_text(text: &mut String, budget: usize, path: &std::path::Path) -> bool {
    if text.len() <= budget {
        return false;
    }
    let notice_for = |kept: usize| {
        format!(
            "\n\n[instruction file truncated: {} exceeded the remaining {budget}-byte budget; only the first {kept} bytes were included. Shorten this file to avoid losing instructions.]",
            path.display()
        )
    };
    // Reserve space for the notice so the result never exceeds `budget`. The
    // placeholder uses the full budget's digit count, so the real notice (with
    // `kept <= budget`) is never longer. When there is no room for both a
    // notice and some content, drop the notice and keep plain truncation.
    let placeholder = notice_for(budget);
    let (content_budget, with_notice) = if placeholder.len() < budget {
        (budget - placeholder.len(), true)
    } else {
        (budget, false)
    };
    let mut cut = content_budget.min(text.len());
    while cut > 0 && !text.is_char_boundary(cut) {
        cut -= 1;
    }
    text.truncate(cut);
    // A file whose kept prefix is only whitespace is skipped by the caller.
    // Appending a notice here would make that prefix non-empty and turn a
    // previously ignored file into a notice-only instruction section.
    if with_notice && !text.trim().is_empty() {
        let notice = notice_for(cut);
        debug_assert!(text.len() + notice.len() <= budget);
        text.push_str(&notice);
    }
    true
}

fn disabled_layer_instruction_paths(config: &toml::Value) -> Vec<std::path::PathBuf> {
    config
        .get("instruction_files")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(std::path::PathBuf::from)
        .collect()
}

#[cfg(test)]
#[path = "agents_md_tests.rs"]
mod tests;
