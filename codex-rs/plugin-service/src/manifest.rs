use codex_config_types::HooksFile;
use codex_config_types::HooksFileLenient;
use codex_config_types::SkippedHookHandler;
use codex_utils_absolute_path::AbsolutePathBuf;
use plugin_service_api::find_plugin_manifest_path;
use serde::Deserialize;
use serde_json::Value as JsonValue;
use std::fs;
use std::path::Component;
use std::path::Path;
const MAX_DEFAULT_PROMPT_COUNT: usize = 3;
const MAX_DEFAULT_PROMPT_LEN: usize = 128;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPluginManifest {
    #[serde(default)]
    name: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    keywords: Vec<String>,
    // Keep manifest paths as raw strings so we can validate the required `./...` syntax before
    // resolving them under the plugin root.
    #[serde(default)]
    skills: Option<String>,
    #[serde(default)]
    mcp_servers: Option<String>,
    #[serde(default)]
    apps: Option<String>,
    #[serde(default)]
    hooks: Option<RawPluginManifestHooks>,
    #[serde(default)]
    interface: Option<RawPluginManifestInterface>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifest {
    pub name: String,
    pub version: Option<String>,
    pub description: Option<String>,
    pub keywords: Vec<String>,
    pub paths: PluginManifestPaths,
    pub interface: Option<PluginManifestInterface>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginManifestPaths {
    pub skills: Option<AbsolutePathBuf>,
    pub mcp_servers: Option<AbsolutePathBuf>,
    pub apps: Option<AbsolutePathBuf>,
    pub hooks: Option<PluginManifestHooks>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PluginManifestHooks {
    Paths(Vec<AbsolutePathBuf>),
    Inline(Vec<HooksFile>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PluginManifestInterface {
    pub display_name: Option<String>,
    pub short_description: Option<String>,
    pub long_description: Option<String>,
    pub developer_name: Option<String>,
    pub category: Option<String>,
    pub capabilities: Vec<String>,
    pub website_url: Option<String>,
    pub privacy_policy_url: Option<String>,
    pub terms_of_service_url: Option<String>,
    pub default_prompt: Option<Vec<String>>,
    pub brand_color: Option<String>,
    pub composer_icon: Option<AbsolutePathBuf>,
    pub logo: Option<AbsolutePathBuf>,
    pub screenshots: Vec<AbsolutePathBuf>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawPluginManifestInterface {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    short_description: Option<String>,
    #[serde(default)]
    long_description: Option<String>,
    #[serde(default)]
    developer_name: Option<String>,
    #[serde(default)]
    category: Option<String>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    #[serde(alias = "websiteURL")]
    website_url: Option<String>,
    #[serde(default)]
    #[serde(alias = "privacyPolicyURL")]
    privacy_policy_url: Option<String>,
    #[serde(default)]
    #[serde(alias = "termsOfServiceURL")]
    terms_of_service_url: Option<String>,
    #[serde(default)]
    default_prompt: Option<RawPluginManifestDefaultPrompt>,
    #[serde(default)]
    brand_color: Option<String>,
    #[serde(default)]
    composer_icon: Option<String>,
    #[serde(default)]
    logo: Option<String>,
    #[serde(default)]
    screenshots: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawPluginManifestDefaultPrompt {
    String(String),
    List(Vec<RawPluginManifestDefaultPromptEntry>),
    Invalid(JsonValue),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawPluginManifestDefaultPromptEntry {
    String(String),
    Invalid(JsonValue),
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum RawPluginManifestHooks {
    Path(String),
    Paths(Vec<String>),
    Inline(HooksFileLenient),
    InlineList(Vec<HooksFileLenient>),
    Invalid(JsonValue),
}

pub fn load_plugin_manifest(plugin_root: &Path) -> Option<PluginManifest> {
    #[cfg(test)]
    crate::manifest::tests_support::record_sync_manifest_read(plugin_root);
    let manifest_path = find_plugin_manifest_path(plugin_root)?;
    let contents = fs::read_to_string(&manifest_path).ok()?;
    parse_plugin_manifest(plugin_root, &manifest_path, &contents)
}

/// Async variant of [`load_plugin_manifest`] for callers on a tokio runtime.
///
/// The sync version blocks the calling thread on `is_file` probes plus a
/// `read_to_string`. On the plugin load path that runs once per plugin inside a
/// `buffered` stream, so a cold page cache parks a worker thread for the whole
/// read. This variant keeps the exact same probe order, parsing and fallbacks;
/// only the I/O is awaited.
pub async fn load_plugin_manifest_async(plugin_root: &Path) -> Option<PluginManifest> {
    #[cfg(test)]
    crate::manifest::tests_support::record_async_manifest_read(plugin_root);
    let manifest_path = find_plugin_manifest_path_async(plugin_root).await?;
    let contents = tokio::fs::read_to_string(&manifest_path).await.ok()?;
    parse_plugin_manifest(plugin_root, &manifest_path, &contents)
}

#[cfg(test)]
pub(crate) mod tests_support {
    // Counts are keyed by plugin root, so a test that asserts on its own temp
    // directory cannot see reads from any concurrently running test. A plain
    // process-wide counter would make that assertion flaky under `cargo test`'s
    // default parallelism.
    use std::collections::HashMap;
    use std::path::Path;
    use std::sync::Mutex;
    use std::sync::PoisonError;

    #[derive(Debug, Default, Clone, Copy)]
    pub(crate) struct ReadCounts {
        pub(crate) sync: usize,
        pub(crate) awaited: usize,
        pub(crate) awaited_hook_reads: usize,
    }

    static READS_BY_ROOT: Mutex<Option<HashMap<String, ReadCounts>>> = Mutex::new(None);

    fn record(plugin_root: &Path, update: impl FnOnce(&mut ReadCounts)) {
        let mut guard = READS_BY_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        let map = guard.get_or_insert_with(HashMap::new);
        let entry = map
            .entry(plugin_root.to_string_lossy().into_owned())
            .or_default();
        update(entry);
    }

    pub(crate) fn record_sync_manifest_read(plugin_root: &Path) {
        record(plugin_root, |counts| counts.sync += 1);
    }

    pub(crate) fn record_async_manifest_read(plugin_root: &Path) {
        record(plugin_root, |counts| counts.awaited += 1);
    }

    /// Hook files are read from the plugin root that owns them.
    pub(crate) fn record_awaited_hook_read(plugin_root: &Path) {
        record(plugin_root, |counts| counts.awaited_hook_reads += 1);
    }

    /// Read and reset the counts recorded for one plugin root.
    pub(crate) fn take_read_counts(plugin_root: &Path) -> ReadCounts {
        let mut guard = READS_BY_ROOT.lock().unwrap_or_else(PoisonError::into_inner);
        guard
            .get_or_insert_with(HashMap::new)
            .remove(&plugin_root.to_string_lossy().into_owned())
            .unwrap_or_default()
    }
}

/// Awaited twin of `find_plugin_manifest_path` with identical candidate order.
pub(crate) async fn find_plugin_manifest_path_async(
    plugin_root: &Path,
) -> Option<std::path::PathBuf> {
    for candidate in plugin_service_api::plugin_manifest_candidate_paths(plugin_root) {
        if tokio::fs::metadata(&candidate)
            .await
            .is_ok_and(|metadata| metadata.is_file())
        {
            return Some(candidate);
        }
    }
    None
}

fn parse_plugin_manifest(
    plugin_root: &Path,
    manifest_path: &Path,
    contents: &str,
) -> Option<PluginManifest> {
    match serde_json::from_str::<RawPluginManifest>(contents) {
        Ok(manifest) => {
            let RawPluginManifest {
                name: raw_name,
                version,
                description,
                keywords,
                skills,
                mcp_servers,
                apps,
                hooks,
                interface,
            } = manifest;
            let name = plugin_root
                .file_name()
                .and_then(|entry| entry.to_str())
                .filter(|_| raw_name.trim().is_empty())
                .unwrap_or(&raw_name)
                .to_string();
            let version = version.and_then(|version| {
                let version = version.trim();
                (!version.is_empty()).then(|| version.to_string())
            });
            let interface = interface.and_then(|interface| {
                let RawPluginManifestInterface {
                    display_name,
                    short_description,
                    long_description,
                    developer_name,
                    category,
                    capabilities,
                    website_url,
                    privacy_policy_url,
                    terms_of_service_url,
                    default_prompt,
                    brand_color,
                    composer_icon,
                    logo,
                    screenshots,
                } = interface;

                let interface = PluginManifestInterface {
                    display_name,
                    short_description,
                    long_description,
                    developer_name,
                    category,
                    capabilities,
                    website_url,
                    privacy_policy_url,
                    terms_of_service_url,
                    default_prompt: resolve_default_prompts(plugin_root, default_prompt.as_ref()),
                    brand_color,
                    composer_icon: resolve_interface_asset_path(
                        plugin_root,
                        "interface.composerIcon",
                        composer_icon.as_deref(),
                    ),
                    logo: resolve_interface_asset_path(
                        plugin_root,
                        "interface.logo",
                        logo.as_deref(),
                    ),
                    screenshots: screenshots
                        .iter()
                        .filter_map(|screenshot| {
                            resolve_interface_asset_path(
                                plugin_root,
                                "interface.screenshots",
                                Some(screenshot),
                            )
                        })
                        .collect(),
                };

                let has_fields = interface.display_name.is_some()
                    || interface.short_description.is_some()
                    || interface.long_description.is_some()
                    || interface.developer_name.is_some()
                    || interface.category.is_some()
                    || !interface.capabilities.is_empty()
                    || interface.website_url.is_some()
                    || interface.privacy_policy_url.is_some()
                    || interface.terms_of_service_url.is_some()
                    || interface.default_prompt.is_some()
                    || interface.brand_color.is_some()
                    || interface.composer_icon.is_some()
                    || interface.logo.is_some()
                    || !interface.screenshots.is_empty();

                has_fields.then_some(interface)
            });
            Some(PluginManifest {
                name,
                version,
                description,
                keywords,
                paths: PluginManifestPaths {
                    skills: resolve_manifest_path(plugin_root, "skills", skills.as_deref()),
                    mcp_servers: resolve_manifest_path(
                        plugin_root,
                        "mcpServers",
                        mcp_servers.as_deref(),
                    ),
                    apps: resolve_manifest_path(plugin_root, "apps", apps.as_deref()),
                    hooks: resolve_manifest_hooks(plugin_root, manifest_path, hooks),
                },
                interface,
            })
        }
        Err(err) => {
            tracing::warn!(
                path = %manifest_path.display(),
                "failed to parse plugin manifest: {err}"
            );
            None
        }
    }
}

fn resolve_manifest_hooks(
    plugin_root: &Path,
    manifest_path: &Path,
    hooks: Option<RawPluginManifestHooks>,
) -> Option<PluginManifestHooks> {
    match hooks? {
        RawPluginManifestHooks::Path(path) => {
            resolve_manifest_path(plugin_root, "hooks", Some(&path))
                .map(|path| PluginManifestHooks::Paths(vec![path]))
        }
        RawPluginManifestHooks::Paths(paths) => {
            let hooks = paths
                .iter()
                .filter_map(|path| resolve_manifest_path(plugin_root, "hooks", Some(path)))
                .collect::<Vec<_>>();
            (!hooks.is_empty()).then_some(PluginManifestHooks::Paths(hooks))
        }
        RawPluginManifestHooks::Inline(hooks) => {
            warn_skipped_handlers(plugin_root, &hooks.skipped);
            Some(PluginManifestHooks::Inline(vec![hooks.file]))
        }
        RawPluginManifestHooks::InlineList(hooks) => {
            for hooks_file in &hooks {
                warn_skipped_handlers(plugin_root, &hooks_file.skipped);
            }
            let files = hooks
                .into_iter()
                .map(|hooks_file| hooks_file.file)
                .collect::<Vec<_>>();
            (!files.is_empty()).then_some(PluginManifestHooks::Inline(files))
        }
        RawPluginManifestHooks::Invalid(value) => {
            warn_invalid_manifest_hooks(manifest_path, &value);
            None
        }
    }
}

/// Emit one warning per manifest whose `hooks` value cannot be interpreted,
/// deduplicated process-wide.
///
/// The same manifest is re-parsed many times per process (once per plugin load,
/// and a load runs on several hot paths), so an un-deduplicated warning floods
/// the log. The key carries the manifest path and the offending JSON type, so a
/// distinct manifest (or a different kind of mistake in the same manifest) still
/// surfaces once on first sight.
fn warn_invalid_manifest_hooks(manifest_path: &Path, value: &JsonValue) {
    let path = manifest_path.display();
    let value_type = json_value_type(value);
    // Path first, matching the `{manifest path}|{kind}|{detail}` shape used for
    // skipped handlers, so per-manifest assertions can filter on the prefix.
    let key = format!("{path}|invalid-hooks|{value_type}");
    let emitted = codex_config_types::warn_skipped_hook_handler_once(&key, || {
        format!(
            "ignoring hooks in {path}: expected a string, string array, object, or object array; found {value_type}"
        )
    });
    #[cfg(test)]
    if emitted {
        record_skipped_hook_warning(&key);
    }
    // `emitted` only feeds the test-only recorder above; consume it so a
    // non-test build does not flag it as unused.
    let _ = emitted;
}

/// Emit one diagnostic per skipped hook handler, deduplicated process-wide.
///
/// The same manifest is re-parsed many times per process (once per plugin load,
/// and a load runs on several hot paths), so an un-deduplicated diagnostic would
/// flood the log. Keying on `(manifest path, event, handler type)` means each
/// distinct skipped handler is reported once for the lifetime of the process,
/// while still making the skip visible on first sight. A genuinely new handler
/// (different event or type) still surfaces.
///
/// Level depends on the handler type:
///
/// * `mcp_tool` is logged at DEBUG, not WARN. It is a *known* upstream handler
///   type, not a codex defect. The bundled plugins (browser, chrome,
///   unified-computer-use) declare `{ "type": "mcp_tool", "tool": "turn_ended" }`
///   against `node_repl` / `cua_repl` so that a host can notify a running REPL
///   that a turn ended and it should run its cleanup handlers. That host — the
///   Desktop app — owns the MCP connection: it launches the `node_repl` /
///   `cua_repl` worker and injects its command/env. Codex only parses the plugin
///   manifest and does not own those MCP connections, so there is no server here
///   to call and skipping the handler is correct behavior, not a missing
///   implementation. Emitting WARN would wrongly imply codex needs to implement
///   `turn_ended` dispatch. (If that ownership ever changes, this is the place to
///   revisit — but do not add a handler just to silence a warning.)
/// * Every other skipped type (e.g. a future `webhook`, or the known-but-
///   unimplemented `prompt` / `agent`) stays at WARN, so a genuinely unknown or
///   unsupported handler is still surfaced.
fn warn_skipped_handlers(plugin_root: &Path, skipped: &[SkippedHookHandler]) {
    if skipped.is_empty() {
        return;
    }
    let Some(manifest_path) = find_plugin_manifest_path(plugin_root) else {
        return;
    };
    for handler in skipped {
        let key = format!(
            "{}|{}|{}",
            manifest_path.display(),
            handler.event,
            handler.handler_type
        );
        let path = manifest_path.display();
        let event = &handler.event;
        let handler_type = &handler.handler_type;
        let reason = &handler.reason;
        // See the doc comment above: `mcp_tool` is a known, host-owned handler
        // type, so its skip is a DEBUG diagnostic rather than a WARN.
        if codex_config_types::is_host_owned_skipped_hook_handler(handler_type) {
            let emitted = codex_config_types::debug_skipped_hook_handler_once(&key, || {
                format!(
                    "skipping host-owned mcp_tool hook handler (event {event}) in {path}: {reason}; \
                     the declaring host owns the MCP connection, so codex does not dispatch it"
                )
            });
            #[cfg(test)]
            if emitted {
                record_skipped_hook_debug(&key);
            }
            // `emitted` only feeds the test-only recorder above; consume it so a
            // non-test build does not flag it as unused.
            let _ = emitted;
        } else {
            let emitted = codex_config_types::warn_skipped_hook_handler_once(&key, || {
                format!(
                    "skipping unsupported hook handler {handler_type} (event {event}) in {path}: {reason}; other handlers are kept"
                )
            });
            #[cfg(test)]
            if emitted {
                record_skipped_hook_warning(&key);
            }
            let _ = emitted;
        }
    }
}

// Test-only log of emitted skip-warning keys, so a test can assert the
// process-level dedup for its own manifest path without depending on a tracing
// subscriber (thread-local, flaky under `cargo test` parallelism) or on a global
// counter (raced by other tests that skip their own handlers).
#[cfg(test)]
fn emitted_skipped_hook_warnings() -> &'static std::sync::Mutex<Vec<String>> {
    static EMITTED: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> = std::sync::OnceLock::new();
    EMITTED.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

#[cfg(test)]
fn record_skipped_hook_warning(key: &str) {
    emitted_skipped_hook_warnings()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(key.to_string());
}

// Test-only log of keys emitted at DEBUG (currently only host-owned `mcp_tool`
// skips), kept separate from the WARN log so tests can assert that a skip went
// to the quiet channel and did *not* produce a WARN.
#[cfg(test)]
fn emitted_skipped_hook_debug() -> &'static std::sync::Mutex<Vec<String>> {
    static EMITTED: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> = std::sync::OnceLock::new();
    EMITTED.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

#[cfg(test)]
fn record_skipped_hook_debug(key: &str) {
    emitted_skipped_hook_debug()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .push(key.to_string());
}

fn resolve_interface_asset_path(
    plugin_root: &Path,
    field: &'static str,
    path: Option<&str>,
) -> Option<AbsolutePathBuf> {
    resolve_manifest_path(plugin_root, field, path)
}

fn resolve_default_prompts(
    plugin_root: &Path,
    value: Option<&RawPluginManifestDefaultPrompt>,
) -> Option<Vec<String>> {
    match value? {
        RawPluginManifestDefaultPrompt::String(prompt) => {
            resolve_default_prompt_str(plugin_root, "interface.defaultPrompt", prompt)
                .map(|prompt| vec![prompt])
        }
        RawPluginManifestDefaultPrompt::List(values) => {
            let mut prompts = Vec::new();
            for (index, item) in values.iter().enumerate() {
                if prompts.len() >= MAX_DEFAULT_PROMPT_COUNT {
                    warn_invalid_default_prompt(
                        plugin_root,
                        "interface.defaultPrompt",
                        &format!("maximum of {MAX_DEFAULT_PROMPT_COUNT} prompts is supported"),
                    );
                    break;
                }

                match item {
                    RawPluginManifestDefaultPromptEntry::String(prompt) => {
                        let field = format!("interface.defaultPrompt[{index}]");
                        if let Some(prompt) =
                            resolve_default_prompt_str(plugin_root, &field, prompt)
                        {
                            prompts.push(prompt);
                        }
                    }
                    RawPluginManifestDefaultPromptEntry::Invalid(value) => {
                        let field = format!("interface.defaultPrompt[{index}]");
                        warn_invalid_default_prompt(
                            plugin_root,
                            &field,
                            &format!("expected a string, found {}", json_value_type(value)),
                        );
                    }
                }
            }

            (!prompts.is_empty()).then_some(prompts)
        }
        RawPluginManifestDefaultPrompt::Invalid(value) => {
            warn_invalid_default_prompt(
                plugin_root,
                "interface.defaultPrompt",
                &format!(
                    "expected a string or array of strings, found {}",
                    json_value_type(value)
                ),
            );
            None
        }
    }
}

fn resolve_default_prompt_str(plugin_root: &Path, field: &str, prompt: &str) -> Option<String> {
    let prompt = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if prompt.is_empty() {
        warn_invalid_default_prompt(plugin_root, field, "prompt must not be empty");
        return None;
    }
    if prompt.chars().count() > MAX_DEFAULT_PROMPT_LEN {
        warn_invalid_default_prompt(
            plugin_root,
            field,
            &format!("prompt must be at most {MAX_DEFAULT_PROMPT_LEN} characters"),
        );
        return None;
    }
    Some(prompt)
}

fn warn_invalid_default_prompt(plugin_root: &Path, field: &str, message: &str) {
    // Plugin authors write `interface.defaultPrompt`; a too-long or too-many
    // prompt is a config diagnostic with no user action, and it is re-emitted
    // on every manifest re-parse (which runs on a hot plugin-load path). Warn
    // once per (manifest path, field, message) for the process instead of every
    // reload.
    let (path_key, path_display) = match find_plugin_manifest_path(plugin_root) {
        Some(manifest_path) => (manifest_path.display().to_string(), Some(manifest_path)),
        None => (plugin_root.display().to_string(), None),
    };
    let key = format!("defaultPrompt|{path_key}|{field}|{message}");
    let field = field.to_string();
    let message = message.to_string();
    codex_config_types::info_skipped_hook_handler_once(&key, || match &path_display {
        Some(manifest_path) => format!(
            "ignoring {field}: {message} (path: {})",
            manifest_path.display()
        ),
        None => format!("ignoring {field}: {message}"),
    });
}

fn json_value_type(value: &JsonValue) -> &'static str {
    match value {
        JsonValue::Null => "null",
        JsonValue::Bool(_) => "boolean",
        JsonValue::Number(_) => "number",
        JsonValue::String(_) => "string",
        JsonValue::Array(_) => "array",
        JsonValue::Object(_) => "object",
    }
}

fn resolve_manifest_path(
    plugin_root: &Path,
    field: &'static str,
    path: Option<&str>,
) -> Option<AbsolutePathBuf> {
    // `plugin.json` paths are required to be relative to the plugin root and we return the
    // normalized absolute path to the rest of the system.
    let path = path?;
    if path.is_empty() {
        return None;
    }
    let Some(relative_path) = path.strip_prefix("./") else {
        tracing::warn!("ignoring {field}: path must start with `./` relative to plugin root");
        return None;
    };
    if relative_path.is_empty() {
        tracing::warn!("ignoring {field}: path must not be `./`");
        return None;
    }

    let mut normalized = std::path::PathBuf::new();
    for component in Path::new(relative_path).components() {
        match component {
            Component::Normal(component) => normalized.push(component),
            Component::ParentDir => {
                tracing::warn!("ignoring {field}: path must not contain '..'");
                return None;
            }
            _ => {
                tracing::warn!("ignoring {field}: path must stay within the plugin root");
                return None;
            }
        }
    }

    AbsolutePathBuf::try_from(plugin_root.join(normalized))
        .map_err(|err| {
            tracing::warn!("ignoring {field}: path must resolve to an absolute path: {err}");
            err
        })
        .ok()
}

#[cfg(test)]
mod tests {
    use super::MAX_DEFAULT_PROMPT_LEN;
    use super::PluginManifest;
    use super::load_plugin_manifest;
    use pretty_assertions::assert_eq;
    use std::fs;
    use std::path::Path;
    use tempfile::tempdir;

    const ALTERNATE_PLUGIN_MANIFEST_RELATIVE_PATH: &str = ".claude-plugin/plugin.json";

    fn write_manifest(plugin_root: &Path, version: Option<&str>, interface: &str) {
        fs::create_dir_all(plugin_root.join(".codex-plugin")).expect("create manifest dir");
        let version = version
            .map(|version| format!("  \"version\": \"{version}\",\n"))
            .unwrap_or_default();
        fs::write(
            plugin_root.join(".codex-plugin/plugin.json"),
            format!(
                r#"{{
  "name": "demo-plugin",
{version}
  "interface": {interface}
}}"#
            ),
        )
        .expect("write manifest");
    }

    fn write_alternate_plugin_manifest(plugin_root: &Path, contents: &str) {
        let manifest_path = plugin_root.join(ALTERNATE_PLUGIN_MANIFEST_RELATIVE_PATH);
        fs::create_dir_all(manifest_path.parent().expect("manifest parent"))
            .expect("create manifest dir");
        fs::write(manifest_path, contents).expect("write manifest");
    }

    fn load_manifest(plugin_root: &Path) -> PluginManifest {
        load_plugin_manifest(plugin_root).expect("load plugin manifest")
    }

    fn write_manifest_with_hooks(plugin_root: &Path, hooks_json: &str) {
        fs::create_dir_all(plugin_root.join(".codex-plugin")).expect("create manifest dir");
        fs::write(
            plugin_root.join(".codex-plugin/plugin.json"),
            format!(r#"{{"name": "demo-plugin", "hooks": {hooks_json}}}"#),
        )
        .expect("write manifest");
    }

    /// A manifest mixing a supported `command` handler with an unsupported
    /// `mcp_tool` handler must keep the command handler and only drop the
    /// unsupported one.
    #[test]
    fn manifest_keeps_command_handler_and_skips_mcp_tool_handler() {
        use super::PluginManifestHooks;

        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          { "type": "command", "command": "echo done" },
          { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" }
        ]
      }
    ]
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);
        let Some(PluginManifestHooks::Inline(files)) = manifest.paths.hooks else {
            panic!(
                "hooks must be parsed inline, got {:?}",
                manifest.paths.hooks
            );
        };
        assert_eq!(files.len(), 1);
        let stop = &files[0].hooks.stop;
        assert_eq!(stop.len(), 1, "the matcher group must be kept");
        assert_eq!(
            stop[0].hooks.len(),
            1,
            "only the supported command handler must remain"
        );
    }

    /// An unknown event (`Interrupt`) must not affect supported events in the
    /// same manifest.
    #[test]
    fn manifest_unknown_event_does_not_drop_supported_event() {
        use super::PluginManifestHooks;

        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Interrupt": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ],
    "PreToolUse": [
      { "matcher": "^Bash$", "hooks": [ { "type": "command", "command": "pre" } ] }
    ]
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);
        let Some(PluginManifestHooks::Inline(files)) = manifest.paths.hooks else {
            panic!("hooks must be parsed inline");
        };
        assert_eq!(
            files[0].hooks.pre_tool_use.len(),
            1,
            "the supported event must survive an unknown sibling event"
        );
        assert!(files[0].hooks.stop.is_empty());
    }

    /// A manifest whose hooks are only unsupported handlers still parses (no
    /// whole-file drop) and yields an empty-but-present hooks file.
    #[test]
    fn manifest_with_only_unsupported_handlers_is_not_dropped_as_invalid() {
        use super::PluginManifestHooks;

        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ]
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);
        // It must resolve to inline hooks (not the `Invalid` fallback), even
        // though every handler was skipped.
        let Some(PluginManifestHooks::Inline(files)) = manifest.paths.hooks else {
            panic!("hooks must be parsed inline, not dropped as invalid");
        };
        // The group is preserved (as an empty group) so positional hook keys
        // stay aligned with the strict parser; only the handler is gone.
        assert_eq!(files[0].hooks.stop.len(), 1);
        assert!(files[0].hooks.stop[0].hooks.is_empty());
    }

    /// Re-parsing the same manifest must warn about a skipped handler only once
    /// for the whole process, while still surfacing a first-time skip.
    ///
    /// Uses a genuinely unknown handler type (`webhook`) so the dedup is
    /// asserted on the WARN path; `mcp_tool` deliberately does not WARN (see
    /// `mcp_tool_handler_is_logged_at_debug_not_warn`).
    #[test]
    fn repeated_manifest_loads_warn_once_per_skipped_handler() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "webhook", "url": "https://example.test/hook" } ] }
    ]
  }
}"#,
        );

        // Load the same manifest several times, as the hot load path does.
        for _ in 0..5 {
            let manifest = load_manifest(&plugin_root);
            assert!(manifest.paths.hooks.is_some());
        }

        // Count emitted warnings for *this* manifest path only, so concurrently
        // running tests that skip their own handlers cannot perturb the count.
        let manifest_path = plugin_root.join(".codex-plugin/plugin.json");
        let manifest_prefix = manifest_path.display().to_string();
        let emitted = super::emitted_skipped_hook_warnings()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|key| key.starts_with(&manifest_prefix))
            .count();
        assert_eq!(
            emitted, 1,
            "the same skipped handler must warn exactly once per process, got {emitted}"
        );
    }

    /// Count the DEBUG-level skip records for *this* manifest path only.
    fn debug_skips_for(plugin_root: &Path) -> Vec<String> {
        let manifest_prefix = plugin_root
            .join(".codex-plugin/plugin.json")
            .display()
            .to_string();
        super::emitted_skipped_hook_debug()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|key| key.starts_with(&manifest_prefix))
            .cloned()
            .collect()
    }

    /// Count the WARN-level skip records for *this* manifest path only.
    fn warn_skips_for(plugin_root: &Path) -> Vec<String> {
        let manifest_prefix = plugin_root
            .join(".codex-plugin/plugin.json")
            .display()
            .to_string();
        super::emitted_skipped_hook_warnings()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|key| key.starts_with(&manifest_prefix))
            .cloned()
            .collect()
    }

    /// A bundled-style `mcp_tool` handler (e.g. the `turn_ended` cleanup hook)
    /// is host-owned: skipping it is correct, so it must go to DEBUG and must
    /// NOT produce a WARN. This is the 9-WARN -> 0 regression guard.
    #[test]
    fn mcp_tool_handler_is_logged_at_debug_not_warn() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Interrupt": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ],
    "SubagentStop": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ],
    "Stop": [
      { "hooks": [ { "type": "mcp_tool", "server": "node_repl", "tool": "turn_ended" } ] }
    ]
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);
        assert!(manifest.paths.hooks.is_some());

        assert!(
            warn_skips_for(&plugin_root).is_empty(),
            "mcp_tool skips must not warn, got {:?}",
            warn_skips_for(&plugin_root)
        );
        let debug = debug_skips_for(&plugin_root);
        assert_eq!(
            debug.len(),
            3,
            "each distinct (event, mcp_tool) skip should be recorded once at DEBUG, got {debug:?}"
        );
    }

    /// A genuinely unknown handler type must still WARN (not be silenced by the
    /// mcp_tool carve-out).
    #[test]
    fn unknown_handler_type_still_warns() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(
            &plugin_root,
            r#"{
  "hooks": {
    "Stop": [
      { "hooks": [ { "type": "webhook", "url": "https://example.test/hook" } ] }
    ]
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);
        assert!(manifest.paths.hooks.is_some());

        let warns = warn_skips_for(&plugin_root);
        assert_eq!(
            warns.len(),
            1,
            "an unknown handler type must still warn, got {warns:?}"
        );
        assert!(
            debug_skips_for(&plugin_root).is_empty(),
            "an unknown handler type must not be routed to DEBUG"
        );
    }

    #[test]
    fn plugin_interface_accepts_legacy_default_prompt_string() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest(
            &plugin_root,
            /*version*/ None,
            r#"{
    "displayName": "Demo Plugin",
    "defaultPrompt": "  Summarize   my inbox  "
  }"#,
        );

        let manifest = load_manifest(&plugin_root);
        let interface = manifest.interface.expect("plugin interface");

        assert_eq!(
            interface.default_prompt,
            Some(vec!["Summarize my inbox".to_string()])
        );
    }

    #[test]
    fn plugin_interface_normalizes_default_prompt_array() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        let too_long = "x".repeat(MAX_DEFAULT_PROMPT_LEN + 1);
        write_manifest(
            &plugin_root,
            /*version*/ None,
            &format!(
                r#"{{
    "displayName": "Demo Plugin",
    "defaultPrompt": [
      " Summarize my inbox ",
      123,
      "{too_long}",
      "   ",
      "Draft the reply  ",
      "Find   my next action",
      "Archive old mail"
    ]
  }}"#
            ),
        );

        let manifest = load_manifest(&plugin_root);
        let interface = manifest.interface.expect("plugin interface");

        assert_eq!(
            interface.default_prompt,
            Some(vec![
                "Summarize my inbox".to_string(),
                "Draft the reply".to_string(),
                "Find my next action".to_string(),
            ])
        );
    }

    #[test]
    fn plugin_interface_ignores_invalid_default_prompt_shape() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest(
            &plugin_root,
            /*version*/ None,
            r#"{
    "displayName": "Demo Plugin",
    "defaultPrompt": { "text": "Summarize my inbox" }
  }"#,
        );

        let manifest = load_manifest(&plugin_root);
        let interface = manifest.interface.expect("plugin interface");

        assert_eq!(interface.default_prompt, None);
    }

    /// A too-long defaultPrompt is a plugin-author config issue with no user
    /// action. Loading the same manifest repeatedly (as the hot plugin-load path
    /// does) must warn about it only once for the process, not on every reload.
    #[test]
    fn invalid_default_prompt_warns_once_per_manifest() {
        use tracing::Level;
        use tracing_subscriber::fmt::format::FmtSpan;
        use tracing_test::internal::MockWriter;

        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        let too_long = "x".repeat(MAX_DEFAULT_PROMPT_LEN + 1);
        write_manifest(
            &plugin_root,
            /*version*/ None,
            &format!(
                r#"{{
    "displayName": "Demo Plugin",
    "defaultPrompt": "{too_long}"
  }}"#
            ),
        );

        let buffer: &'static std::sync::Mutex<Vec<u8>> =
            Box::leak(Box::new(std::sync::Mutex::new(Vec::new())));
        let subscriber = tracing_subscriber::fmt()
            .with_level(true)
            .with_ansi(false)
            // INFO so the demoted diagnostic is still captured; a WARN-only
            // subscriber would hide the regression this test guards against.
            .with_max_level(Level::INFO)
            .with_span_events(FmtSpan::NONE)
            .with_writer(MockWriter::new(buffer))
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);

        // `info_skipped_hook_handler_once` lives in another crate, so its
        // `info!` callsite has a *process-global* interest that is computed once
        // and cached. A sibling test that hits the same callsite without an
        // INFO-level subscriber can cache it as `never`, after which a
        // thread-local `set_default` subscriber (which does not participate in
        // interest rebuilds) can no longer observe it. That is the real reason
        // this test only failed when run alongside siblings, not a shared dedup
        // key (the key includes this test's unique tempdir path).
        //
        // Fix: force the callsite to be *registered* (one throwaway emit on this
        // thread, so registration cannot be lost to a concurrent sibling), then
        // rebuild the interest cache while OUR subscriber is the active
        // dispatcher so the callsite is re-evaluated as enabled. The throwaway
        // line is cleared before the measured loop, so it never affects the
        // assertion below. The dedup key is distinct, so it does not consume the
        // real key the loop uses.
        codex_config_types::info_skipped_hook_handler_once(
            "__default_prompt_warn_once_interest_warmup__",
            || "interest warmup".to_string(),
        );
        buffer.lock().expect("buffer lock").clear();
        tracing::callsite::rebuild_interest_cache();

        for _ in 0..4 {
            let manifest = load_manifest(&plugin_root);
            assert_eq!(manifest.interface.and_then(|i| i.default_prompt), None);
        }

        let logs =
            String::from_utf8(buffer.lock().expect("buffer lock").clone()).expect("utf8 logs");
        // The line must carry the INFO level, proving the demotion took effect
        // (a WARN line here would also match the text).
        assert!(
            logs.contains("INFO") && logs.contains("ignoring interface.defaultPrompt"),
            "defaultPrompt diagnostic must be logged at INFO: {logs}"
        );
        let count = logs.matches("ignoring interface.defaultPrompt").count();
        assert_eq!(
            count, 1,
            "the same defaultPrompt issue must be reported exactly once per process, got {count}:\n{logs}"
        );
    }

    #[test]
    fn plugin_manifest_reads_trimmed_version() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest(
            &plugin_root,
            Some(" 1.2.3-beta+7 "),
            r#"{
    "displayName": "Demo Plugin"
  }"#,
        );

        let manifest = load_manifest(&plugin_root);

        assert_eq!(manifest.version, Some("1.2.3-beta+7".to_string()));
    }

    #[test]
    fn plugin_manifest_reads_keywords() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        fs::create_dir_all(plugin_root.join(".codex-plugin")).expect("create manifest dir");
        fs::write(
            plugin_root.join(".codex-plugin/plugin.json"),
            r#"{
  "name": "demo-plugin",
  "keywords": ["api-key", "developer tools"]
}"#,
        )
        .expect("write manifest");

        let manifest = load_manifest(&plugin_root);

        assert_eq!(
            manifest.keywords,
            vec!["api-key".to_string(), "developer tools".to_string()]
        );
    }

    #[test]
    fn plugin_manifest_uses_alternate_discoverable_path() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_alternate_plugin_manifest(
            &plugin_root,
            r#"{
  "name": "demo-plugin",
  "version": " 2.0.0 ",
  "interface": {
    "displayName": "Fallback Plugin"
  }
}"#,
        );

        let manifest = load_manifest(&plugin_root);

        assert_eq!(manifest.version, Some("2.0.0".to_string()));
        assert_eq!(
            manifest
                .interface
                .as_ref()
                .and_then(|interface| interface.display_name.as_deref()),
            Some("Fallback Plugin")
        );
    }

    /// Count the warnings this manifest emitted, filtered by path prefix so
    /// concurrently running tests on their own manifests cannot perturb it.
    fn invalid_hook_warnings_for(plugin_root: &Path) -> Vec<String> {
        let manifest_prefix = plugin_root
            .join(".codex-plugin/plugin.json")
            .display()
            .to_string();
        super::emitted_skipped_hook_warnings()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .iter()
            .filter(|key| key.starts_with(&manifest_prefix) && key.contains("|invalid-hooks|"))
            .cloned()
            .collect()
    }

    /// An uninterpretable `hooks` value must name the manifest it came from, so
    /// the log points at a real file instead of an anonymous warning.
    #[test]
    fn invalid_hooks_warning_names_the_manifest_path() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(&plugin_root, "42");

        let manifest = load_manifest(&plugin_root);
        assert!(
            manifest.paths.hooks.is_none(),
            "an invalid hooks value must still resolve to no hooks"
        );

        let emitted = invalid_hook_warnings_for(&plugin_root);
        assert_eq!(emitted.len(), 1, "exactly one warning, got {emitted:?}");
        let manifest_path = plugin_root
            .join(".codex-plugin/plugin.json")
            .display()
            .to_string();
        assert!(
            emitted[0].starts_with(&manifest_path),
            "warning key must carry the manifest path, got {}",
            emitted[0]
        );
        assert!(
            emitted[0].contains("invalid-hooks") && emitted[0].contains("number"),
            "warning key must carry the error kind and JSON type, got {}",
            emitted[0]
        );
    }

    /// Re-parsing the same manifest (the hot load path) must warn only once.
    #[test]
    fn repeated_invalid_hooks_warn_once_per_manifest() {
        let tmp = tempdir().expect("tempdir");
        let plugin_root = tmp.path().join("demo-plugin");
        write_manifest_with_hooks(&plugin_root, "42");

        for _ in 0..5 {
            let manifest = load_manifest(&plugin_root);
            assert!(manifest.paths.hooks.is_none());
        }

        let emitted = invalid_hook_warnings_for(&plugin_root);
        assert_eq!(
            emitted.len(),
            1,
            "the same invalid hooks must warn exactly once per process, got {emitted:?}"
        );
    }

    /// Dedup is keyed on the manifest path, so a second manifest with the same
    /// mistake still surfaces its own warning.
    #[test]
    fn distinct_manifests_each_warn_for_invalid_hooks() {
        let tmp = tempdir().expect("tempdir");
        let first_root = tmp.path().join("first-plugin");
        let second_root = tmp.path().join("second-plugin");
        write_manifest_with_hooks(&first_root, "42");
        write_manifest_with_hooks(&second_root, "42");

        assert!(load_manifest(&first_root).paths.hooks.is_none());
        assert!(load_manifest(&second_root).paths.hooks.is_none());

        assert_eq!(
            invalid_hook_warnings_for(&first_root).len(),
            1,
            "the first manifest must warn once"
        );
        assert_eq!(
            invalid_hook_warnings_for(&second_root).len(),
            1,
            "the second manifest must warn independently"
        );
    }

    /// Valid hooks in every supported shape must keep resolving exactly as
    /// before and must never emit the invalid-hooks warning.
    #[test]
    fn valid_hook_shapes_resolve_without_invalid_warning() {
        let tmp = tempdir().expect("tempdir");

        // A string path and a string array resolve to `Paths`.
        let path_root = tmp.path().join("path-plugin");
        fs::create_dir_all(path_root.join(".codex-plugin")).expect("create manifest dir");
        fs::write(
            path_root.join(".codex-plugin/plugin.json"),
            r#"{"name": "demo-plugin", "hooks": "./hooks.json"}"#,
        )
        .expect("write manifest");
        let manifest = load_manifest(&path_root);
        let Some(super::PluginManifestHooks::Paths(paths)) = manifest.paths.hooks else {
            panic!("a string hooks value must resolve to paths");
        };
        assert_eq!(paths.len(), 1);
        assert!(invalid_hook_warnings_for(&path_root).is_empty());

        // An object and an object array resolve to `Inline`.
        let object_root = tmp.path().join("object-plugin");
        write_manifest_with_hooks(
            &object_root,
            r#"{
  "hooks": {
    "PreToolUse": [
      { "matcher": "^Bash$", "hooks": [ { "type": "command", "command": "pre" } ] }
    ]
  }
}"#,
        );
        let manifest = load_manifest(&object_root);
        let Some(super::PluginManifestHooks::Inline(files)) = manifest.paths.hooks else {
            panic!("an object hooks value must resolve inline");
        };
        assert_eq!(files.len(), 1);
        assert!(invalid_hook_warnings_for(&object_root).is_empty());

        let list_root = tmp.path().join("list-plugin");
        write_manifest_with_hooks(
            &list_root,
            r#"[
  { "hooks": { "Stop": [ { "hooks": [ { "type": "command", "command": "done" } ] } ] } }
]"#,
        );
        let manifest = load_manifest(&list_root);
        let Some(super::PluginManifestHooks::Inline(files)) = manifest.paths.hooks else {
            panic!("an object array hooks value must resolve inline");
        };
        assert_eq!(files.len(), 1);
        assert!(invalid_hook_warnings_for(&list_root).is_empty());
    }
}
