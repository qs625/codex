use std::collections::HashSet;
use std::path::Path;
use std::path::PathBuf;
use std::sync::OnceLock;

/// Whether `name` is a crate name from the `codex-rs` workspace.
///
/// The lint has to tell first-party crates (whose call sites it should check)
/// apart from third-party dependencies such as `std` or `tokio` (which it must
/// not flag). It used to rely on the `codex_` crate-name prefix, which no
/// longer exists after the workspace crates dropped it, so the set is now
/// derived from the workspace manifests themselves.
pub fn is_workspace_crate_name(name: &str) -> bool {
    workspace_crate_names().contains(name)
}

fn workspace_crate_names() -> &'static HashSet<String> {
    static NAMES: OnceLock<HashSet<String>> = OnceLock::new();
    NAMES.get_or_init(|| {
        discover_workspace_manifest()
            .and_then(|manifest| load_workspace_crate_names(&manifest))
            .filter(|names| !names.is_empty())
            .unwrap_or_else(fallback_crate_names)
    })
}

/// Locate the workspace manifest of the crate currently being compiled.
fn discover_workspace_manifest() -> Option<PathBuf> {
    let mut manifests: Vec<PathBuf> = Vec::new();
    let mut starts: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::var_os("CARGO_MANIFEST_DIR") {
        starts.push(PathBuf::from(dir));
    }
    if let Ok(cwd) = std::env::current_dir() {
        starts.push(cwd);
    }
    // Source builds only: the lint crate lives in the same checkout as
    // `codex-rs`, which lets `cargo test` in this directory find the workspace.
    let lint_crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    starts.push(lint_crate_dir.to_path_buf());
    manifests.push(lint_crate_dir.join("../../codex-rs/Cargo.toml"));
    manifests.push(lint_crate_dir.join("../codex-rs/Cargo.toml"));

    starts
        .iter()
        .find_map(|start| find_workspace_manifest(start))
        .or_else(|| {
            manifests
                .into_iter()
                .find(|manifest| is_workspace_manifest(manifest))
        })
}

fn find_workspace_manifest(start: &Path) -> Option<PathBuf> {
    for dir in start.ancestors() {
        let manifest = dir.join("Cargo.toml");
        if is_workspace_manifest(&manifest) {
            return Some(manifest);
        }
    }
    None
}

fn is_workspace_manifest(manifest: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(manifest) else {
        return false;
    };
    // Require a `members` array: the lint crate is its own `[workspace]`
    // with no members, and must not shadow the `codex-rs` workspace.
    parse_toml_entries(&text)
        .iter()
        .any(|entry| entry.table == "workspace" && entry.key == "members")
}

fn fallback_crate_names() -> HashSet<String> {
    // The pre-rename test-support crates. Used only when the workspace
    // manifests cannot be read; keeps the filter conservative (unknown crates
    // are skipped) instead of flagging third-party call sites.
    ["app_test_support", "core_test_support", "mcp_test_support"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn load_workspace_crate_names(manifest: &Path) -> Option<HashSet<String>> {
    let root = manifest.parent()?;
    let text = std::fs::read_to_string(manifest).ok()?;
    let entries = parse_toml_entries(&text);

    let mut crate_dirs: Vec<PathBuf> = Vec::new();
    for entry in &entries {
        if entry.table == "workspace" && entry.key == "members" {
            for member in extract_quoted_strings(&entry.value) {
                crate_dirs.extend(expand_member(&root.join(member)));
            }
        }
        if entry.table.starts_with("workspace.dependencies") {
            let path = if entry.key == "path" {
                extract_quoted_strings(&entry.value).into_iter().next()
            } else {
                find_string_assignment(&entry.value, "path")
            };
            if let Some(path) = path {
                crate_dirs.push(root.join(path));
            }
        }
    }

    let mut names = HashSet::new();
    let mut visited: HashSet<PathBuf> = HashSet::new();
    while let Some(dir) = crate_dirs.pop() {
        if !visited.insert(dir.clone()) {
            continue;
        }
        let crate_manifest = dir.join("Cargo.toml");
        let Ok(text) = std::fs::read_to_string(&crate_manifest) else {
            continue;
        };
        let entries = parse_toml_entries(&text);
        if let Some(name) = crate_name(&entries) {
            names.insert(name);
        }
        // Follow path dependencies too: not every first-party crate is a
        // workspace member or a `[workspace.dependencies]` entry (for example
        // `windows-sandbox-rs`).
        for entry in &entries {
            if !is_dependency_table(&entry.table) {
                continue;
            }
            if entry.key == "path" {
                if let Some(path) = extract_quoted_strings(&entry.value).into_iter().next() {
                    crate_dirs.push(dir.join(path));
                }
            } else if let Some(path) = find_string_assignment(&entry.value, "path") {
                crate_dirs.push(dir.join(path));
            }
        }
    }

    Some(names)
}

fn expand_member(path: &Path) -> Vec<PathBuf> {
    if !path.to_string_lossy().contains('*') {
        return vec![path.to_path_buf()];
    }
    let Some(parent) = path.parent() else {
        return Vec::new();
    };
    let Ok(read_dir) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    read_dir
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|candidate| candidate.join("Cargo.toml").is_file())
        .collect()
}

fn is_dependency_table(table: &str) -> bool {
    table.split('.').any(|part| {
        matches!(
            part,
            "dependencies" | "dev-dependencies" | "build-dependencies"
        )
    })
}

fn crate_name(entries: &[Entry]) -> Option<String> {
    let package_name = entries
        .iter()
        .find(|entry| entry.table == "package" && entry.key == "name")
        .and_then(|entry| extract_quoted_strings(&entry.value).into_iter().next())?;
    let lib_name = entries
        .iter()
        .find(|entry| entry.table == "lib" && entry.key == "name")
        .and_then(|entry| extract_quoted_strings(&entry.value).into_iter().next());
    Some(lib_name.unwrap_or_else(|| package_name.replace('-', "_")))
}

struct Entry {
    table: String,
    key: String,
    value: String,
}

fn parse_toml_entries(text: &str) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut table = String::new();
    let mut lines = text.lines();
    while let Some(raw_line) = lines.next() {
        let line = strip_comment(raw_line);
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(header) = line.strip_prefix('[') {
            if let Some(header) = header.strip_suffix(']') {
                table = header.trim_matches(['[', ']']).trim().to_string();
                continue;
            }
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut value = value.trim().to_string();
        while !is_balanced(&value) {
            let Some(next) = lines.next() else {
                break;
            };
            let next = strip_comment(next);
            let next = next.trim();
            if next.is_empty() {
                continue;
            }
            value.push(' ');
            value.push_str(next);
        }
        entries.push(Entry {
            table: table.clone(),
            key: key.trim().to_string(),
            value,
        });
    }
    entries
}

fn strip_comment(line: &str) -> String {
    let mut result = String::with_capacity(line.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in line.chars() {
        if let Some(active) = quote {
            result.push(ch);
            if escaped {
                escaped = false;
            } else if ch == '\\' && active == '"' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                result.push(ch);
            }
            '#' => break,
            _ => result.push(ch),
        }
    }
    result
}

fn is_balanced(value: &str) -> bool {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in value.chars() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' && active == '"' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            '[' | '{' => depth += 1,
            ']' | '}' => depth -= 1,
            _ => {}
        }
    }
    quote.is_none() && depth <= 0
}

fn extract_quoted_strings(value: &str) -> Vec<String> {
    let mut strings = Vec::new();
    let mut chars = value.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '"' && ch != '\'' {
            continue;
        }
        let quote = ch;
        let mut current = String::new();
        let mut escaped = false;
        for next in chars.by_ref() {
            if escaped {
                current.push(next);
                escaped = false;
            } else if next == '\\' && quote == '"' {
                escaped = true;
            } else if next == quote {
                break;
            } else {
                current.push(next);
            }
        }
        strings.push(current);
    }
    strings
}

/// Find `key = "..."` inside an inline table or a table body.
fn find_string_assignment(value: &str, key: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut search_from = 0;
    while let Some(offset) = value[search_from..].find(key) {
        let start = search_from + offset;
        let before_ok = start == 0
            || !bytes[start - 1].is_ascii_alphanumeric()
                && bytes[start - 1] != b'_'
                && bytes[start - 1] != b'-';
        let rest = &value[start + key.len()..];
        let rest_trimmed = rest.trim_start();
        if before_ok && rest_trimmed.starts_with('=') {
            let after_eq = rest_trimmed[1..].trim_start();
            if after_eq.starts_with('"') || after_eq.starts_with('\'') {
                return extract_quoted_strings(after_eq).into_iter().next();
            }
        }
        search_from = start + key.len();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_workspace_manifest() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../codex-rs/Cargo.toml")
    }

    #[test]
    fn reads_workspace_crate_names_from_manifests() {
        let names =
            load_workspace_crate_names(&repo_workspace_manifest()).expect("manifest readable");
        assert!(names.contains("app_server"));
        assert!(names.contains("state"));
        assert!(names.contains("thread_service"));
        assert!(names.contains("utils_absolute_path"));
        assert!(names.contains("core_test_support"));
        assert!(names.contains("windows_sandbox"));
        assert!(!names.contains("std"));
        assert!(!names.contains("tokio"));
    }

    #[test]
    fn parses_member_and_lib_names() {
        let entries = parse_toml_entries(
            r#"
[package]
name = "demo-crate"
version.workspace = true

[lib]
name = "demo_lib"

[dependencies]
other = { path = "../other" }
"#,
        );
        assert_eq!(crate_name(&entries).as_deref(), Some("demo_lib"));
        let dep = entries
            .iter()
            .find(|entry| entry.table == "dependencies" && entry.key == "other")
            .expect("dependency entry");
        assert_eq!(
            find_string_assignment(&dep.value, "path").as_deref(),
            Some("../other")
        );
    }

    #[test]
    fn lib_name_defaults_to_snake_case_package_name() {
        let entries = parse_toml_entries("[package]\nname = \"thread-service\"\n");
        assert_eq!(crate_name(&entries).as_deref(), Some("thread_service"));
    }

    #[test]
    fn multiline_members_array_is_parsed() {
        let entries = parse_toml_entries(
            r#"
[workspace]
members = [
    "app-server",
    "ext/guardian",
]
resolver = "2"
"#,
        );
        let members = entries
            .iter()
            .find(|entry| entry.table == "workspace" && entry.key == "members")
            .expect("members entry");
        assert_eq!(
            extract_quoted_strings(&members.value),
            vec!["app-server".to_string(), "ext/guardian".to_string()]
        );
    }
}
