//! Key derivation for servers whose `tools/list` is expensive to repeat.
//!
//! A catalog is cached only when its key is derived from *content or version*
//! facts. Nothing here reads a clock: the same installation keeps the same key
//! forever, and any real change (upgrade, reinstall, different args) yields a
//! different key, so the stale entry is simply never read again.
//!
//! Invalidation is install-shaped, not byte-exact: an in-place rewrite of a
//! file under `dist/` that leaves the package version and directory metadata
//! unchanged will not be noticed. See [`rea_key_material`] for the tradeoff.

use std::path::Path;

use config_types::McpServerTransportConfig;

use crate::mcp_tools_cache::McpToolsCacheContext;
use crate::mcp_tools_cache::ServerToolsCache;

/// Cache schema for the generic MCP tool-catalog cache.
///
/// Bump when the on-disk shape changes; older files then read as `Invalid` and
/// are refetched rather than mis-parsed.
///
/// v2: `ToolInfo::namespace_description` no longer carries MCP `initialize`
/// instructions (they moved to the `MCP Servers` init-context section), so
/// caches written by v1 would replay the removed duplication. Reading them as
/// `Invalid` forces one refetch instead.
pub(crate) const MCP_TOOLS_CACHE_SCHEMA_VERSION: u8 = 2;

const MCP_TOOLS_CACHE_DIR: &str = "cache/mcp_server_tools";

/// Servers whose catalog we persist. Everything else fetches normally.
///
/// Deliberately narrow: only a server that is both expensive to start and
/// known to publish a static catalog belongs here.
pub(crate) fn cached_server_tools(
    codex_home: &Path,
    server_name: &str,
    transport: &McpServerTransportConfig,
) -> Option<ServerToolsCache> {
    let key_material = match server_name {
        "rea" => rea_key_material(transport)?,
        _ => return None,
    };
    Some(ServerToolsCache {
        context: McpToolsCacheContext {
            codex_home: codex_home.to_path_buf(),
            cache_dir: MCP_TOOLS_CACHE_DIR,
            key_material,
        },
        schema_version: MCP_TOOLS_CACHE_SCHEMA_VERSION,
    })
}

/// `rea` ships as an npm package whose entry script is a ~6KB loader; the tool
/// definitions live under `dist/`. Hashing the whole 232MB tree costs ~40s, so
/// the key uses the package version plus the `dist` directory's identity.
///
/// Known limitation: the `dist` signals are directory-level (mtime, inode,
/// top-level entry count). An npm install/upgrade/reinstall rewrites the
/// directory and changes them, but editing a file *in place* under `dist/`
/// without touching the directory (same version, same entry count, mtime
/// restored) would keep the old key and serve a stale catalog. That is
/// accepted: it needs a deliberate hand-edit of a global npm install, and a
/// recursive walk to catch it costs ~12-15ms per session, a third of the
/// latency budget this cache exists to protect.
fn rea_key_material(transport: &McpServerTransportConfig) -> Option<String> {
    let McpServerTransportConfig::Stdio {
        command,
        args,
        env,
        env_vars,
        ..
    } = transport
    else {
        return None;
    };

    let package_root = rea_package_root(command)?;
    let version = std::fs::read_to_string(package_root.join("package.json"))
        .ok()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(&raw).ok())
        .and_then(|json| json.get("version")?.as_str().map(str::to_string));
    // `dist` is where the tool definitions live. Its directory metadata is a
    // cheap rewrite signal (~0.1ms); hashing the 232MB tree instead costs ~40s.
    let dist_dir = package_root.join("dist");
    let dist_meta = std::fs::metadata(&dist_dir).ok();
    let dist_mtime_ns = dist_meta
        .as_ref()
        .and_then(|meta| meta.modified().ok())
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|since| since.as_nanos());
    #[cfg(unix)]
    let dist_inode = {
        use std::os::unix::fs::MetadataExt;
        dist_meta.as_ref().map(MetadataExt::ino)
    };
    #[cfg(not(unix))]
    let dist_inode: Option<u64> = None;
    let dist_entries = std::fs::read_dir(&dist_dir)
        .map(std::iter::Iterator::count)
        .ok();

    let mut env_keys = env
        .iter()
        .flatten()
        .map(|(key, _)| key.clone())
        .chain(env_vars.iter().map(|var| var.name().to_string()))
        .collect::<Vec<_>>();
    env_keys.sort();

    let material = serde_json::json!({
        "server": "rea",
        "command": command,
        "args": args,
        "env_keys": env_keys,
        "package_version": version,
        "dist_mtime_ns": dist_mtime_ns,
        "dist_inode": dist_inode,
        "dist_entries": dist_entries,
    });
    serde_json::to_string(&material).ok()
}

/// Resolve `<...>/node_modules/rea-agents` from a `rea` command path.
fn rea_package_root(command: &str) -> Option<std::path::PathBuf> {
    // `rea` is normally a symlink into the package's `scripts/` directory.
    let resolved = std::fs::canonicalize(command).ok()?;
    resolved
        .ancestors()
        .find(|dir| dir.file_name().is_some_and(|name| name == "rea-agents"))
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;
    use config_types::McpServerEnvVar;

    fn stdio(command: &str, args: &[&str]) -> McpServerTransportConfig {
        McpServerTransportConfig::Stdio {
            command: command.to_string(),
            args: args.iter().map(|arg| (*arg).to_string()).collect(),
            env: None,
            env_vars: Vec::new(),
            cwd: None,
        }
    }

    /// Build a fake npm install layout so the key can be exercised without the
    /// real `rea` package.
    fn fake_rea_install(root: &std::path::Path, version: &str) -> std::path::PathBuf {
        let package = root.join("node_modules").join("rea-agents");
        std::fs::create_dir_all(package.join("dist")).unwrap();
        std::fs::create_dir_all(package.join("scripts")).unwrap();
        std::fs::write(
            package.join("package.json"),
            format!(r#"{{"name":"rea-agents","version":"{version}"}}"#),
        )
        .unwrap();
        std::fs::write(
            package.join("dist").join("catalog.js"),
            "export const x = 1;\n",
        )
        .unwrap();
        let entry = package.join("scripts").join("rea.mjs");
        std::fs::write(&entry, "#!/usr/bin/env node\n").unwrap();
        entry
    }

    fn key_for(command: &std::path::Path, args: &[&str]) -> String {
        cached_server_tools(
            std::path::Path::new("/tmp"),
            "rea",
            &stdio(command.to_str().unwrap(), args),
        )
        .expect("rea should be cacheable")
        .context
        .key_material
    }

    #[test]
    fn rea_key_is_stable_across_calls() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        assert_eq!(key_for(&entry, &["mcp"]), key_for(&entry, &["mcp"]));
    }

    #[test]
    fn rea_key_changes_with_package_version() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        let before = key_for(&entry, &["mcp"]);
        std::fs::write(
            tmp.path().join("node_modules/rea-agents/package.json"),
            r#"{"name":"rea-agents","version":"6.8.0"}"#,
        )
        .unwrap();
        assert_ne!(before, key_for(&entry, &["mcp"]));
    }

    #[test]
    fn rea_key_changes_with_args() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        assert_ne!(
            key_for(&entry, &["mcp"]),
            key_for(&entry, &["mcp", "--verbose"])
        );
    }

    #[test]
    fn rea_key_changes_when_dist_is_rewritten() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        let before = key_for(&entry, &["mcp"]);
        // A reinstall keeps the version but replaces the payload directory.
        let dist = tmp.path().join("node_modules/rea-agents/dist");
        std::fs::remove_dir_all(&dist).unwrap();
        std::fs::create_dir_all(&dist).unwrap();
        std::fs::write(dist.join("catalog.js"), "export const x = 2;\n").unwrap();
        std::fs::write(dist.join("extra.js"), "export const y = 1;\n").unwrap();
        assert_ne!(before, key_for(&entry, &["mcp"]));
    }

    /// Documents the accepted boundary: rewriting a file in place, without
    /// changing the package version or the `dist` directory metadata, keeps the
    /// old key. Only an install-shaped change invalidates the cache.
    #[test]
    fn rea_key_does_not_track_in_place_file_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        let before = key_for(&entry, &["mcp"]);
        let catalog = tmp.path().join("node_modules/rea-agents/dist/catalog.js");

        // Overwriting an existing file changes its own mtime but not the
        // containing directory's, and the entry count is unchanged.
        std::fs::write(&catalog, "export const x = 2;\n").unwrap();

        assert_eq!(
            before,
            key_for(&entry, &["mcp"]),
            "in-place edits are a known blind spot; installs are what invalidate"
        );
    }

    #[test]
    fn rea_key_ignores_env_values_but_tracks_env_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        let mut with_env = stdio(entry.to_str().unwrap(), &["mcp"]);
        if let McpServerTransportConfig::Stdio { env, .. } = &mut with_env {
            *env = Some([("REA_TOKEN".to_string(), "secret".to_string())].into());
        }
        let with_secret = cached_server_tools(std::path::Path::new("/tmp"), "rea", &with_env)
            .unwrap()
            .context
            .key_material;
        // Same key names, different secret value: the value must not leak in.
        if let McpServerTransportConfig::Stdio { env, .. } = &mut with_env {
            *env = Some([("REA_TOKEN".to_string(), "other".to_string())].into());
        }
        let with_other_secret = cached_server_tools(std::path::Path::new("/tmp"), "rea", &with_env)
            .unwrap()
            .context
            .key_material;
        assert_eq!(with_secret, with_other_secret);
        assert!(!with_secret.contains("secret"));

        let mut other_keys = stdio(entry.to_str().unwrap(), &["mcp"]);
        if let McpServerTransportConfig::Stdio { env_vars, .. } = &mut other_keys {
            env_vars.push(McpServerEnvVar::Name("REA_TOKEN".to_string()));
        }
        // Declaring the env var (without a value) is a different key than none.
        let declared_only = cached_server_tools(std::path::Path::new("/tmp"), "rea", &other_keys)
            .unwrap()
            .context
            .key_material;
        // ...but declaring the key at all is different from declaring none.
        assert_ne!(key_for(&entry, &["mcp"]), declared_only);
    }

    #[test]
    fn only_rea_is_cacheable() {
        let tmp = tempfile::tempdir().unwrap();
        let entry = fake_rea_install(tmp.path(), "6.7.0");
        let transport = stdio(entry.to_str().unwrap(), &["mcp"]);
        assert!(cached_server_tools(std::path::Path::new("/tmp"), "rea", &transport).is_some());
        assert!(
            cached_server_tools(
                std::path::Path::new("/tmp"),
                "some-other-server",
                &transport
            )
            .is_none()
        );
    }
}
