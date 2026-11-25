//! Codex Apps support for the host-owned apps MCP server.
//!
//! This module owns the pieces that are unique to ChatGPT-hosted app
//! connectors: cache scoping by authenticated user, disk cache reads/writes,
//! connector allow-list filtering, and the normalization that turns app
//! connector/tool metadata into model-visible MCP callable names.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex as StdMutex;
use std::time::Instant;
use std::time::SystemTime;

use crate::mcp::CODEX_APPS_MCP_SERVER_NAME;
use crate::runtime::emit_duration;
use crate::tools::MCP_TOOLS_CACHE_WRITE_DURATION_METRIC;
use codex_connectors_api::filter::is_connector_id_allowed;
use codex_connectors_api::metadata::sanitize_name;
use mcp_types::CodexAppsToolsCacheKey;
use mcp_types::ToolInfo;
use serde::Deserialize;
use serde::Serialize;
use sha1::Digest;
use sha1::Sha1;

pub(crate) const CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION: u8 = 2;

#[derive(Clone)]
pub(crate) struct CodexAppsToolsCacheContext {
    pub(crate) codex_home: PathBuf,
    pub(crate) user_key: CodexAppsToolsCacheKey,
}

impl CodexAppsToolsCacheContext {
    pub(crate) fn cache_path(&self) -> PathBuf {
        let user_key_json = serde_json::to_string(&self.user_key).unwrap_or_default();
        let user_key_hash = sha1_hex(&user_key_json);
        self.codex_home
            .join(CODEX_APPS_TOOLS_CACHE_DIR)
            .join(format!("{user_key_hash}.json"))
    }
}

pub(crate) enum CachedCodexAppsToolsLoad {
    Hit(Vec<ToolInfo>),
    Missing,
    Invalid,
}

/// In-process memo of the last successfully parsed disk cache.
///
/// The disk file stays the single persistence authority: this only avoids
/// re-running `serde_json::from_slice` on a 1MB+ payload on every turn. The
/// entry is keyed by path + file length + mtime, so a rewrite (including one
/// from another process) is detected. Writes also invalidate explicitly so we
/// do not rely on mtime granularity.
struct MemoEntry {
    path: PathBuf,
    len: u64,
    modified: Option<SystemTime>,
    /// Raw parsed tools, BEFORE connector allow-list filtering.
    ///
    /// Filtering depends on `originator()`, which is not provably stable within
    /// a process (it can be set after the first read), so the filter is applied
    /// per call rather than memoized.
    tools: Arc<Vec<ToolInfo>>,
}

static CACHE_MEMO: LazyLock<StdMutex<Option<MemoEntry>>> = LazyLock::new(|| StdMutex::new(None));

#[cfg(test)]
static PARSE_COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Number of times the disk cache has actually been deserialized.
#[cfg(test)]
pub(crate) fn parse_count() -> usize {
    PARSE_COUNT.load(std::sync::atomic::Ordering::SeqCst)
}

#[cfg(test)]
pub(crate) fn reset_parse_count() {
    PARSE_COUNT.store(0, std::sync::atomic::Ordering::SeqCst);
}

/// Clear the process-wide memo so a test starts from a known state.
#[cfg(test)]
pub(crate) fn reset_cache_memo() {
    if let Ok(mut guard) = CACHE_MEMO.lock() {
        *guard = None;
    }
}

fn memo_lookup(
    path: &std::path::Path,
    len: u64,
    modified: Option<SystemTime>,
) -> Option<Arc<Vec<ToolInfo>>> {
    let guard = CACHE_MEMO.lock().ok()?;
    let entry = guard.as_ref()?;
    if entry.path.as_path() == path && entry.len == len && entry.modified == modified {
        Some(Arc::clone(&entry.tools))
    } else {
        None
    }
}

fn memo_store(path: PathBuf, len: u64, modified: Option<SystemTime>, tools: Arc<Vec<ToolInfo>>) {
    if let Ok(mut guard) = CACHE_MEMO.lock() {
        *guard = Some(MemoEntry {
            path,
            len,
            modified,
            tools,
        });
    }
}

/// Drop the memo entry if it belongs to `path`.
///
/// A stale entry for a different path is left alone: a later read for that path
/// is still validated by its own length + mtime.
fn memo_invalidate(path: &std::path::Path) {
    if let Ok(mut guard) = CACHE_MEMO.lock()
        && guard
            .as_ref()
            .is_some_and(|entry| entry.path.as_path() == path)
    {
        *guard = None;
    }
}

pub(crate) fn normalize_codex_apps_tool_title(
    server_name: &str,
    connector_name: Option<&str>,
    value: &str,
) -> String {
    if server_name != CODEX_APPS_MCP_SERVER_NAME {
        return value.to_string();
    }

    let Some(connector_name) = connector_name
        .map(str::trim)
        .filter(|name| !name.is_empty())
    else {
        return value.to_string();
    };

    let prefix = format!("{connector_name}_");
    if let Some(stripped) = value.strip_prefix(&prefix)
        && !stripped.is_empty()
    {
        return stripped.to_string();
    }

    value.to_string()
}

pub(crate) fn normalize_codex_apps_callable_name(
    server_name: &str,
    tool_name: &str,
    connector_id: Option<&str>,
    connector_name: Option<&str>,
) -> String {
    if server_name != CODEX_APPS_MCP_SERVER_NAME {
        return tool_name.to_string();
    }

    let tool_name = sanitize_name(tool_name);

    if let Some(connector_name) = connector_name
        .map(str::trim)
        .map(sanitize_name)
        .filter(|name| !name.is_empty())
        && let Some(stripped) = tool_name.strip_prefix(&connector_name)
        && !stripped.is_empty()
    {
        return stripped.to_string();
    }

    if let Some(connector_id) = connector_id
        .map(str::trim)
        .map(sanitize_name)
        .filter(|name| !name.is_empty())
        && let Some(stripped) = tool_name.strip_prefix(&connector_id)
        && !stripped.is_empty()
    {
        return stripped.to_string();
    }

    tool_name
}

pub(crate) fn normalize_codex_apps_callable_namespace(
    server_name: &str,
    connector_name: Option<&str>,
) -> String {
    if server_name == CODEX_APPS_MCP_SERVER_NAME
        && let Some(connector_name) = connector_name
    {
        format!("mcp__{}__{}", server_name, sanitize_name(connector_name))
    } else {
        format!("mcp__{server_name}__")
    }
}

pub(crate) fn write_cached_codex_apps_tools_if_needed(
    server_name: &str,
    cache_context: Option<&CodexAppsToolsCacheContext>,
    tools: &[ToolInfo],
) {
    if server_name != CODEX_APPS_MCP_SERVER_NAME {
        return;
    }

    if let Some(cache_context) = cache_context {
        let cache_write_start = Instant::now();
        write_cached_codex_apps_tools(cache_context, tools);
        emit_duration(
            MCP_TOOLS_CACHE_WRITE_DURATION_METRIC,
            cache_write_start.elapsed(),
            &[],
        );
    }
}

pub(crate) fn load_startup_cached_codex_apps_tools_snapshot(
    server_name: &str,
    cache_context: Option<&CodexAppsToolsCacheContext>,
) -> Option<Vec<ToolInfo>> {
    if server_name != CODEX_APPS_MCP_SERVER_NAME {
        return None;
    }

    let cache_context = cache_context?;

    match load_cached_codex_apps_tools(cache_context) {
        CachedCodexAppsToolsLoad::Hit(tools) => Some(tools),
        CachedCodexAppsToolsLoad::Missing | CachedCodexAppsToolsLoad::Invalid => None,
    }
}

#[cfg(test)]
pub(crate) fn read_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
) -> Option<Vec<ToolInfo>> {
    match load_cached_codex_apps_tools(cache_context) {
        CachedCodexAppsToolsLoad::Hit(tools) => Some(tools),
        CachedCodexAppsToolsLoad::Missing | CachedCodexAppsToolsLoad::Invalid => None,
    }
}

pub(crate) fn load_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
) -> CachedCodexAppsToolsLoad {
    let cache_path = cache_context.cache_path();
    // Stat first: a matching length + mtime means the bytes we parsed last time
    // are still what is on disk, so we can skip both the read and the parse.
    let metadata = match std::fs::metadata(&cache_path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return CachedCodexAppsToolsLoad::Missing;
        }
        Err(_) => return CachedCodexAppsToolsLoad::Invalid,
    };
    let len = metadata.len();
    let modified = metadata.modified().ok();
    // Without an mtime we cannot prove the bytes are unchanged, so fall back to
    // reading and parsing every time rather than risking a stale catalog.
    let memoizable = modified.is_some();
    let memoized = if memoizable {
        memo_lookup(&cache_path, len, modified)
    } else {
        None
    };
    let tools = match memoized {
        Some(tools) => tools,
        None => {
            let bytes = match std::fs::read(&cache_path) {
                Ok(bytes) => bytes,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    return CachedCodexAppsToolsLoad::Missing;
                }
                Err(_) => return CachedCodexAppsToolsLoad::Invalid,
            };
            let cache: CodexAppsToolsDiskCache = match serde_json::from_slice(&bytes) {
                Ok(cache) => cache,
                Err(_) => return CachedCodexAppsToolsLoad::Invalid,
            };
            if cache.schema_version != CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION {
                return CachedCodexAppsToolsLoad::Invalid;
            }
            #[cfg(test)]
            PARSE_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let tools = Arc::new(cache.tools);
            if memoizable {
                memo_store(cache_path, len, modified, Arc::clone(&tools));
            }
            tools
        }
    };
    // Allow-list filtering stays per call: it depends on `originator()`, which
    // can change after the first read in the same process.
    CachedCodexAppsToolsLoad::Hit(filter_disallowed_codex_apps_tools(tools.as_ref().clone()))
}

pub(crate) fn write_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
    tools: &[ToolInfo],
) {
    let cache_path = cache_context.cache_path();
    if let Some(parent) = cache_path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let tools = filter_disallowed_codex_apps_tools(tools.to_vec());
    let Ok(bytes) = serde_json::to_vec_pretty(&CodexAppsToolsDiskCache {
        schema_version: CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION,
        tools,
    }) else {
        return;
    };
    if std::fs::write(&cache_path, bytes).is_ok() {
        // Do not rely on mtime granularity to notice our own rewrite.
        memo_invalidate(&cache_path);
    }
}

pub(crate) fn filter_disallowed_codex_apps_tools(tools: Vec<ToolInfo>) -> Vec<ToolInfo> {
    tools
        .into_iter()
        .filter(|tool| {
            tool.connector_id.as_deref().is_none_or(|id| {
                is_connector_id_allowed(id, transport_client_identity::originator().value.as_str())
            })
        })
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct CodexAppsToolsDiskCache {
    schema_version: u8,
    tools: Vec<ToolInfo>,
}

const CODEX_APPS_TOOLS_CACHE_DIR: &str = "cache/codex_apps_tools";

fn sha1_hex(s: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(s.as_bytes());
    let sha1 = hasher.finalize();
    format!("{sha1:x}")
}
