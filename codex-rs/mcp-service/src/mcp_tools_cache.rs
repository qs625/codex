//! Generic on-disk cache for an MCP server's tool catalog.
//!
//! A server whose `tools/list` is expensive (a Node child that takes ~1s to
//! initialize) can hand its catalog to this cache so a later session can seed
//! `startup_snapshot` without waiting on the child. The cache is a pure
//! accelerator: every read failure path degrades to a real fetch, and the
//! caller decides what (if anything) to filter on top.
//!
//! Callers own the key material. It must describe *content or version* facts
//! only — never wall-clock time — so the cache cannot expire on its own.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::LazyLock;
use std::sync::Mutex as StdMutex;
use std::time::SystemTime;

use mcp_types::ToolInfo;
use serde::Deserialize;
use serde::Serialize;
use sha1::Digest;
use sha1::Sha1;

/// Where one server's cached catalog lives.
///
/// `key_material` is opaque to this module; it is hashed into the file name so
/// two different key states never collide and neither is overwritten.
#[derive(Clone, Debug)]
pub(crate) struct McpToolsCacheContext {
    pub(crate) codex_home: PathBuf,
    /// Home-relative directory, e.g. `cache/codex_apps_tools`.
    pub(crate) cache_dir: &'static str,
    pub(crate) key_material: String,
}

impl McpToolsCacheContext {
    pub(crate) fn cache_path(&self) -> PathBuf {
        self.codex_home
            .join(self.cache_dir)
            .join(format!("{}.json", sha1_hex(&self.key_material)))
    }
}

pub(crate) enum CachedToolsLoad {
    /// Shared, not cloned: a 200-tool catalog is several MB, and every turn
    /// reads it. Callers take an owned copy only at the final handoff.
    Hit(Arc<Vec<ToolInfo>>),
    Missing,
    Invalid,
}

/// In-process memo of the last successfully parsed disk cache.
///
/// The disk file stays the single persistence authority: this only avoids
/// re-running `serde_json::from_slice` on a multi-MB payload on every turn. The
/// entry is keyed by path + file length + mtime, so a rewrite (including one
/// from another process) is detected. Writes also invalidate explicitly so we
/// do not rely on mtime granularity.
struct MemoEntry {
    len: u64,
    modified: Option<SystemTime>,
    /// Raw parsed tools, BEFORE any caller-specific filtering.
    ///
    /// Filtering can depend on process-global state that is not provably stable
    /// within a process, so it is applied per call rather than memoized.
    tools: Arc<Vec<ToolInfo>>,
}

/// Keyed by cache path so servers sharing this module never evict each other.
///
/// Bounded to keep a pathological key churn (many stale versions) from growing
/// the process footprint. When full, an arbitrary entry is dropped: hits
/// refresh recency but the map is not a true LRU, so eviction is not
/// guaranteed to pick the least-recently-used path.
const MEMO_CAPACITY: usize = 4;

static CACHE_MEMO: LazyLock<StdMutex<HashMap<PathBuf, MemoEntry>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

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
        guard.clear();
    }
}

fn memo_lookup(
    path: &std::path::Path,
    len: u64,
    modified: Option<SystemTime>,
) -> Option<Arc<Vec<ToolInfo>>> {
    let mut guard = CACHE_MEMO.lock().ok()?;
    let entry = guard.get(path)?;
    if entry.len == len && entry.modified == modified {
        // Refresh recency so the working set survives capacity eviction.
        let entry = guard.remove(path)?;
        guard.insert(path.to_path_buf(), entry);
        guard.get(path).map(|entry| Arc::clone(&entry.tools))
    } else {
        guard.remove(path);
        None
    }
}

fn memo_store(path: PathBuf, len: u64, modified: Option<SystemTime>, tools: Arc<Vec<ToolInfo>>) {
    if let Ok(mut guard) = CACHE_MEMO.lock() {
        if guard.len() >= MEMO_CAPACITY && !guard.contains_key(&path) {
            if let Some(evicted) = guard.keys().next().cloned() {
                guard.remove(&evicted);
            }
        }
        guard.insert(
            path,
            MemoEntry {
                len,
                modified,
                tools,
            },
        );
    }
}

/// Drop the memo entry if it belongs to `path`.
///
/// A stale entry for a different path is left alone: a later read for that path
/// is still validated by its own length + mtime.
fn memo_invalidate(path: &std::path::Path) {
    if let Ok(mut guard) = CACHE_MEMO.lock() {
        guard.remove(path);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct ToolsDiskCache {
    schema_version: u8,
    tools: Vec<ToolInfo>,
}

/// Read the cached catalog, applying `schema_version` validation.
///
/// Returns raw tools; callers apply their own post-processing. Any unreadable
/// or unrecognized file reports `Invalid` (or `Missing` when absent) so the
/// caller falls back to a real fetch instead of failing.
pub(crate) fn load_cached_tools(
    context: &McpToolsCacheContext,
    schema_version: u8,
) -> CachedToolsLoad {
    let cache_path = context.cache_path();
    // Stat first: a matching length + mtime means the bytes we parsed last time
    // are still what is on disk, so we can skip both the read and the parse.
    let metadata = match std::fs::metadata(&cache_path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return CachedToolsLoad::Missing;
        }
        Err(_) => return CachedToolsLoad::Invalid,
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
                    return CachedToolsLoad::Missing;
                }
                Err(_) => return CachedToolsLoad::Invalid,
            };
            let cache: ToolsDiskCache = match serde_json::from_slice(&bytes) {
                Ok(cache) => cache,
                Err(_) => return CachedToolsLoad::Invalid,
            };
            if cache.schema_version != schema_version {
                return CachedToolsLoad::Invalid;
            }
            #[cfg(test)]
            PARSE_COUNT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let tools = Arc::new(cache.tools);
            if memoizable {
                memo_store(cache_path.clone(), len, modified, Arc::clone(&tools));
            }
            tools
        }
    };
    CachedToolsLoad::Hit(tools)
}

/// Persist the catalog. Every failure is swallowed on purpose: the cache may
/// never become a prerequisite for a successful fetch.
pub(crate) fn write_cached_tools(
    context: &McpToolsCacheContext,
    schema_version: u8,
    tools: &[ToolInfo],
) {
    let cache_path = context.cache_path();
    if let Some(parent) = cache_path.parent()
        && std::fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(&ToolsDiskCache {
        schema_version,
        tools: tools.to_vec(),
    }) else {
        return;
    };
    // Skip the write when the payload is byte-identical. Re-writing the same
    // catalog would change the file's mtime, invalidate the memo, and force the
    // next read to re-parse a multi-MB payload for no reason.
    if std::fs::read(&cache_path).is_ok_and(|existing| existing == bytes) {
        return;
    }
    if std::fs::write(&cache_path, bytes).is_ok() {
        // Do not rely on mtime granularity to notice our own rewrite.
        memo_invalidate(&cache_path);
    }
}

pub(crate) fn sha1_hex(value: &str) -> String {
    let mut hasher = Sha1::new();
    hasher.update(value.as_bytes());
    let sha1 = hasher.finalize();
    format!("{sha1:x}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcp_types::McpTool;

    fn tool(name: &str) -> ToolInfo {
        ToolInfo {
            server_name: "rea".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: None,
            callable_name: name.to_string(),
            callable_namespace: "mcp__rea__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                name,
                format!("tool {name}"),
                serde_json::json!({"type": "object", "properties": {"a": {"type": "string"}}}),
            ),
            connector_id: None,
            connector_name: None,
            plugin_display_names: Vec::new(),
        }
    }

    fn plain(home: &std::path::Path, key: &str) -> ServerToolsCache {
        ServerToolsCache {
            context: McpToolsCacheContext {
                codex_home: home.to_path_buf(),
                cache_dir: "cache/mcp_server_tools",
                key_material: key.to_string(),
            },
            schema_version: 1,
            kind: ToolsCacheKind::Plain,
        }
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn write_then_read_round_trips_byte_identically() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = plain(home.path(), "k1");
        let tools = vec![tool("alpha"), tool("beta")];
        cache.write(&tools);
        assert!(
            cache.context.cache_path().exists(),
            "cache file must be written"
        );

        let Some(loaded) = cache.startup_snapshot() else {
            panic!("a written cache must seed the startup snapshot");
        };
        assert_eq!(
            serde_json::to_vec(&tools).unwrap(),
            serde_json::to_vec(loaded.as_ref()).unwrap()
        );
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn missing_cache_yields_no_snapshot() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        assert!(plain(home.path(), "absent").startup_snapshot().is_none());
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn corrupt_cache_is_invalid_and_not_a_snapshot() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = plain(home.path(), "corrupt");
        std::fs::create_dir_all(cache.context.cache_path().parent().unwrap()).unwrap();
        std::fs::write(cache.context.cache_path(), b"{not json").unwrap();
        assert!(matches!(cache.load(), CachedToolsLoad::Invalid));
        assert!(cache.startup_snapshot().is_none());
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn schema_mismatch_is_invalid() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let writer = plain(home.path(), "schema");
        writer.write(&[tool("alpha")]);
        let mut reader = writer.clone();
        reader.schema_version = writer.schema_version + 1;
        assert!(matches!(reader.load(), CachedToolsLoad::Invalid));
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn unwritable_directory_does_not_panic_or_block() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        let cache = plain(home.path(), "unwritable");
        // A regular file where the cache directory should be makes create_dir_all fail.
        std::fs::write(home.path().join("cache"), b"").unwrap();
        cache.write(&[tool("alpha")]);
        // The write was dropped, and reading still degrades to "no snapshot".
        assert!(cache.startup_snapshot().is_none());
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn key_change_invalidates_without_touching_the_old_file() {
        reset_cache_memo();
        let home = tempfile::tempdir().unwrap();
        plain(home.path(), "v1").write(&[tool("alpha")]);
        let v2 = plain(home.path(), "v2");
        assert!(
            v2.startup_snapshot().is_none(),
            "a new key must not reuse v1"
        );
        assert!(
            plain(home.path(), "v1").startup_snapshot().is_some(),
            "the v1 entry must remain readable"
        );
    }

    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn memo_avoids_reparsing_but_detects_rewrites() {
        reset_cache_memo();
        reset_parse_count();
        let home = tempfile::tempdir().unwrap();
        let cache = plain(home.path(), "memo");
        cache.write(&[tool("alpha")]);
        let _ = cache.load();
        let _ = cache.load();
        assert_eq!(parse_count(), 1, "second read must come from the memo");

        // Rewriting through the API invalidates the memo explicitly.
        cache.write(&[tool("beta")]);
        assert_eq!(
            cache.load().unwrap_first_callable_name(),
            "beta",
            "a rewrite must be observed"
        );
    }

    trait LoadExt {
        fn unwrap_first_callable_name(self) -> String;
    }

    /// Rewriting an identical catalog must not touch the file: a new mtime
    /// would invalidate the memo and force a needless multi-MB re-parse.
    #[test]
    #[serial_test::serial(mcp_tools_cache_memo)]
    fn identical_rewrite_keeps_the_memo_warm() {
        reset_cache_memo();
        reset_parse_count();
        let home = tempfile::tempdir().unwrap();
        let cache = plain(home.path(), "idempotent");
        let tools = vec![tool("alpha"), tool("beta")];
        cache.write(&tools);
        let _ = cache.load();
        assert_eq!(parse_count(), 1);

        let mtime_before = std::fs::metadata(cache.context.cache_path())
            .unwrap()
            .modified()
            .unwrap();
        cache.write(&tools);
        let mtime_after = std::fs::metadata(cache.context.cache_path())
            .unwrap()
            .modified()
            .unwrap();
        assert_eq!(mtime_before, mtime_after, "identical write must be skipped");

        let _ = cache.load();
        assert_eq!(
            parse_count(),
            1,
            "the memo must survive an identical rewrite"
        );
    }

    impl LoadExt for CachedToolsLoad {
        fn unwrap_first_callable_name(self) -> String {
            match self {
                CachedToolsLoad::Hit(tools) => tools[0].callable_name.clone(),
                CachedToolsLoad::Missing => panic!("expected hit, got missing"),
                CachedToolsLoad::Invalid => panic!("expected hit, got invalid"),
            }
        }
    }
}

/// Which server a cached catalog belongs to.
///
/// The only behavioral difference today is codex_apps' connector allow-list,
/// which must be applied per read rather than memoized.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ToolsCacheKind {
    CodexApps,
    Plain,
}

/// A server's cache binding: where the file lives plus how to interpret it.
#[derive(Clone, Debug)]
pub(crate) struct ServerToolsCache {
    pub(crate) context: McpToolsCacheContext,
    pub(crate) schema_version: u8,
    pub(crate) kind: ToolsCacheKind,
}

impl ServerToolsCache {
    /// Tools to seed `startup_snapshot` with, or `None` to block on the child.
    pub(crate) fn startup_snapshot(&self) -> Option<Arc<Vec<ToolInfo>>> {
        match self.load() {
            CachedToolsLoad::Hit(tools) => Some(tools),
            CachedToolsLoad::Missing | CachedToolsLoad::Invalid => None,
        }
    }

    /// Cached tools for the in-process `listed_tools` fast path.
    pub(crate) fn load(&self) -> CachedToolsLoad {
        match load_cached_tools(&self.context, self.schema_version) {
            CachedToolsLoad::Hit(tools) => CachedToolsLoad::Hit(self.apply_filter_shared(tools)),
            CachedToolsLoad::Missing => CachedToolsLoad::Missing,
            CachedToolsLoad::Invalid => CachedToolsLoad::Invalid,
        }
    }

    /// Persist a freshly fetched catalog. Failures are intentionally silent.
    pub(crate) fn write(&self, tools: &[ToolInfo]) {
        let filtered = self.apply_filter(tools.to_vec());
        write_cached_tools(&self.context, self.schema_version, &filtered);
    }

    /// Persist a fetched catalog, emitting the cache-write duration only for
    /// the server that has always reported it.
    ///
    /// codex_apps' write metric is part of its observable contract; the generic
    /// servers added later must not start emitting a new series.
    pub(crate) fn write_with_metric(&self, tools: &[ToolInfo]) {
        if self.kind == ToolsCacheKind::CodexApps {
            let start = std::time::Instant::now();
            self.write(tools);
            crate::runtime::emit_duration(
                crate::tools::MCP_TOOLS_CACHE_WRITE_DURATION_METRIC,
                start.elapsed(),
                &[],
            );
        } else {
            self.write(tools);
        }
    }

    fn apply_filter(&self, tools: Vec<ToolInfo>) -> Vec<ToolInfo> {
        match self.kind {
            ToolsCacheKind::CodexApps => {
                crate::codex_apps::filter_disallowed_codex_apps_tools(tools)
            }
            ToolsCacheKind::Plain => tools,
        }
    }

    /// Apply the per-read filter without copying the catalog when it is a
    /// no-op. Only codex_apps' connector allow-list needs an owned copy.
    fn apply_filter_shared(&self, tools: Arc<Vec<ToolInfo>>) -> Arc<Vec<ToolInfo>> {
        match self.kind {
            ToolsCacheKind::CodexApps => Arc::new(
                crate::codex_apps::filter_disallowed_codex_apps_tools(tools.as_ref().clone()),
            ),
            ToolsCacheKind::Plain => tools,
        }
    }
}
