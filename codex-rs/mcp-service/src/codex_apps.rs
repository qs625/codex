//! Codex Apps support for the host-owned apps MCP server.
//!
//! This module owns the pieces that are unique to ChatGPT-hosted app
//! connectors: cache scoping by authenticated user, connector allow-list
//! filtering, and the normalization that turns app connector/tool metadata into
//! model-visible MCP callable names.
//!
//! The disk-cache mechanics themselves live in [`crate::mcp_tools_cache`] so
//! other expensive MCP servers can reuse them; this module only supplies the
//! user-scoped key and the connector allow-list filter.

use std::path::PathBuf;

use crate::mcp::CODEX_APPS_MCP_SERVER_NAME;
use crate::mcp_tools_cache::CachedToolsLoad;
use crate::mcp_tools_cache::McpToolsCacheContext;
use crate::mcp_tools_cache::load_cached_tools;
use crate::mcp_tools_cache::sha1_hex;
use crate::mcp_tools_cache::write_cached_tools;
use codex_connectors_api::filter::is_connector_id_allowed;
use codex_connectors_api::metadata::sanitize_name;
use mcp_types::CodexAppsToolsCacheKey;
use mcp_types::ToolInfo;

pub(crate) const CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION: u8 = 2;

#[derive(Clone)]
pub(crate) struct CodexAppsToolsCacheContext {
    pub(crate) codex_home: PathBuf,
    pub(crate) user_key: CodexAppsToolsCacheKey,
}

impl CodexAppsToolsCacheContext {
    #[allow(dead_code)] // Kept for the existing cache tests, which exercise the user-scoped wrappers directly.
    pub(crate) fn cache_path(&self) -> PathBuf {
        let user_key_json = serde_json::to_string(&self.user_key).unwrap_or_default();
        let user_key_hash = sha1_hex(&user_key_json);
        self.codex_home
            .join(CODEX_APPS_TOOLS_CACHE_DIR)
            .join(format!("{user_key_hash}.json"))
    }

    /// Projection onto the shared cache module.
    ///
    /// The directory and file name are derived from `cache_path()` above, so
    /// existing on-disk caches keep resolving to exactly the same file.
    fn as_tools_cache_context(&self) -> McpToolsCacheContext {
        McpToolsCacheContext {
            codex_home: self.codex_home.clone(),
            cache_dir: CODEX_APPS_TOOLS_CACHE_DIR,
            key_material: serde_json::to_string(&self.user_key).unwrap_or_default(),
        }
    }
}

/// Bind a user-scoped context to the shared cache machinery.
pub(crate) fn codex_apps_tools_cache(
    context: &CodexAppsToolsCacheContext,
) -> crate::mcp_tools_cache::ServerToolsCache {
    crate::mcp_tools_cache::ServerToolsCache {
        context: context.as_tools_cache_context(),
        schema_version: CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION,
        kind: crate::mcp_tools_cache::ToolsCacheKind::CodexApps,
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

// Kept for the existing cache tests, which exercise the user-scoped wrappers directly.
#[allow(dead_code)]
pub(crate) fn load_startup_cached_codex_apps_tools_snapshot(
    server_name: &str,
    cache_context: Option<&CodexAppsToolsCacheContext>,
) -> Option<Vec<ToolInfo>> {
    if server_name != CODEX_APPS_MCP_SERVER_NAME {
        return None;
    }

    let cache_context = cache_context?;

    match load_cached_codex_apps_tools(cache_context) {
        CachedToolsLoad::Hit(tools) => Some(tools.as_ref().clone()),
        CachedToolsLoad::Missing | CachedToolsLoad::Invalid => None,
    }
}

#[cfg(test)]
pub(crate) fn read_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
) -> Option<Vec<ToolInfo>> {
    match load_cached_codex_apps_tools(cache_context) {
        CachedToolsLoad::Hit(tools) => Some(tools.as_ref().clone()),
        CachedToolsLoad::Missing | CachedToolsLoad::Invalid => None,
    }
}

/// Read the user-scoped cache and apply the connector allow-list.
///
/// The shared module owns the read/validate/memo mechanics; this wrapper keeps
/// the per-call allow-list filtering, which depends on `originator()` and can
/// change after the first read in the same process.
// Kept for the existing cache tests, which exercise the user-scoped wrappers directly.
#[allow(dead_code)]
pub(crate) fn load_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
) -> CachedToolsLoad {
    match load_cached_tools(
        &cache_context.as_tools_cache_context(),
        CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION,
    ) {
        CachedToolsLoad::Hit(tools) => CachedToolsLoad::Hit(std::sync::Arc::new(
            filter_disallowed_codex_apps_tools(tools.as_ref().clone()),
        )),
        CachedToolsLoad::Missing => CachedToolsLoad::Missing,
        CachedToolsLoad::Invalid => CachedToolsLoad::Invalid,
    }
}

// Kept for the existing cache tests, which exercise the user-scoped wrappers directly.
#[allow(dead_code)]
pub(crate) fn write_cached_codex_apps_tools(
    cache_context: &CodexAppsToolsCacheContext,
    tools: &[ToolInfo],
) {
    let filtered = filter_disallowed_codex_apps_tools(tools.to_vec());
    write_cached_tools(
        &cache_context.as_tools_cache_context(),
        CODEX_APPS_TOOLS_CACHE_SCHEMA_VERSION,
        &filtered,
    );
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

const CODEX_APPS_TOOLS_CACHE_DIR: &str = "cache/codex_apps_tools";
