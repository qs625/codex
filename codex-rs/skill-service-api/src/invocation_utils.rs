use std::collections::HashMap;
use std::fs;
use std::path::Path;

use crate::SkillLoadOutcome;
use crate::SkillMetadata;
use codex_utils_absolute_path::AbsolutePathBuf;

pub fn build_implicit_skill_path_indexes(
    skills: Vec<SkillMetadata>,
) -> (
    HashMap<AbsolutePathBuf, SkillMetadata>,
    HashMap<AbsolutePathBuf, SkillMetadata>,
    HashMap<AbsolutePathBuf, SkillMetadata>,
) {
    let mut by_scripts_dir = HashMap::new();
    let mut by_skill_doc_path = HashMap::new();
    let mut by_root_dir = HashMap::new();
    // Targets indexed through an escaping `references/` symlink. The previous
    // implementation enumerated every reference tree in skill order and let
    // later skills overwrite earlier entries, so a target living inside a
    // later skill's `references/` was attributed to that later skill. Replay
    // that ordering here; the list is empty for the normal (symlink-free) tree.
    let mut escaped_targets: Vec<AbsolutePathBuf> = Vec::new();
    for skill in skills {
        let skill_doc_path = canonicalize_if_exists(&skill.path_to_skills_md);
        by_skill_doc_path.insert(skill_doc_path, skill.clone());

        if let Some(skill_dir) = skill.path_to_skills_md.parent() {
            let skill_root_dir = canonicalize_if_exists(&skill_dir);
            // Any file that resolves under the skill directory -- including
            // everything in a regular `references/` tree -- is covered by
            // `detect_skill_doc_read`'s ancestor walk over this map, so those
            // files are deliberately not pre-filled into `by_skill_doc_path`.
            // Enumerating them cost one `readdir` per reference directory on
            // every cold load (one real skill ships ~650 of them) and could
            // never change the lookup result.
            by_root_dir.insert(skill_root_dir.clone(), skill.clone());
            let scripts_dir = canonicalize_if_exists(&skill_dir.join("scripts"));
            by_scripts_dir.insert(scripts_dir, skill.clone());

            // Emulate the old enumeration's overwrite order for targets that
            // an earlier skill indexed through an escaping symlink but that
            // live inside this skill's own reference tree. Only pay for the
            // extra `canonicalize` when an escaping target actually exists.
            if !escaped_targets.is_empty() {
                let references_dir = skill_dir.join("references");
                // Only a real directory can own files; a `references` symlink
                // to a file must not capture an unrelated target.
                if fs::metadata(references_dir.as_path()).is_ok_and(|m| m.is_dir()) {
                    let references_dir = canonicalize_if_exists(&references_dir);
                    for target in &escaped_targets {
                        if target.as_path().starts_with(references_dir.as_path()) {
                            by_skill_doc_path.insert(target.clone(), skill.clone());
                        }
                    }
                }
            }

            // Symlinks are the exception: the loader follows them, and the old
            // implementation keyed those files by their *resolved* path, which
            // the ancestor walk cannot reach when the target lives outside the
            // skill directory. Only such entries are enumerated, so the normal
            // tree keeps the zero-enumeration fast path.
            let escaped = escaped_reference_files(&skill_dir, &skill_root_dir);
            escaped_targets.extend(escaped.iter().cloned());
            for reference_path in escaped {
                by_skill_doc_path.insert(reference_path, skill.clone());
            }
        }
    }

    (by_scripts_dir, by_skill_doc_path, by_root_dir)
}

pub fn detect_implicit_skill_invocation_for_command(
    outcome: &SkillLoadOutcome,
    command: &str,
    workdir: &AbsolutePathBuf,
) -> Option<SkillMetadata> {
    let workdir = canonicalize_if_exists(workdir);
    let tokens = tokenize_command(command);
    let tokens = unwrap_rtk_tokens(tokens.as_slice());

    if let Some(candidate) = detect_skill_script_run(outcome, tokens, &workdir) {
        return Some(candidate);
    }

    detect_skill_doc_read(outcome, tokens, &workdir)
}

fn tokenize_command(command: &str) -> Vec<String> {
    shlex::split(command)
        .unwrap_or_else(|| command.split_whitespace().map(str::to_string).collect())
}

fn script_run_token(tokens: &[String]) -> Option<&str> {
    const RUNNERS: [&str; 10] = [
        "python", "python3", "bash", "zsh", "sh", "node", "deno", "ruby", "perl", "pwsh",
    ];
    const SCRIPT_EXTENSIONS: [&str; 7] = [".py", ".sh", ".js", ".ts", ".rb", ".pl", ".ps1"];

    let tokens = unwrap_rtk_tokens(tokens);
    let runner_token = tokens.first()?;
    let runner = command_basename(runner_token).to_ascii_lowercase();
    let runner = runner.strip_suffix(".exe").unwrap_or(&runner);
    if !RUNNERS.contains(&runner) {
        return None;
    }

    let mut script_token = None;
    for token in tokens.iter().skip(1) {
        if token == "--" || token.starts_with('-') {
            continue;
        }
        script_token = Some(token.as_str());
        break;
    }
    let script_token = script_token?;
    if SCRIPT_EXTENSIONS
        .iter()
        .any(|extension| script_token.to_ascii_lowercase().ends_with(extension))
    {
        return Some(script_token);
    }

    None
}

fn detect_skill_script_run(
    outcome: &SkillLoadOutcome,
    tokens: &[String],
    workdir: &AbsolutePathBuf,
) -> Option<SkillMetadata> {
    let script_token = script_run_token(tokens)?;
    let script_path = Path::new(script_token);
    let script_path = canonicalize_if_exists(&workdir.join(script_path));

    for path in script_path.ancestors() {
        if let Some(candidate) = outcome.implicit_skills_by_scripts_dir.get(&path) {
            return Some(candidate.clone());
        }
    }

    None
}

fn detect_skill_doc_read(
    outcome: &SkillLoadOutcome,
    tokens: &[String],
    workdir: &AbsolutePathBuf,
) -> Option<SkillMetadata> {
    let tokens = unwrap_rtk_tokens(tokens);
    if !command_reads_file(tokens) {
        return None;
    }

    for token in tokens.iter().skip(1) {
        if token.starts_with('-') {
            continue;
        }
        let path = Path::new(token);
        let candidate_path = canonicalize_if_exists(&workdir.join(path));
        if let Some(candidate) = outcome.implicit_skills_by_doc_path.get(&candidate_path) {
            return Some(candidate.clone());
        }
        for ancestor in candidate_path.ancestors() {
            let Ok(ancestor) = AbsolutePathBuf::try_from(ancestor.to_path_buf()) else {
                continue;
            };
            if let Some(candidate) = outcome.implicit_skills_by_root_dir.get(&ancestor) {
                return Some(candidate.clone());
            }
        }
    }

    None
}

fn command_reads_file(tokens: &[String]) -> bool {
    const READERS: [&str; 8] = ["cat", "sed", "head", "tail", "less", "more", "bat", "awk"];
    let tokens = unwrap_rtk_tokens(tokens);
    let Some(program) = tokens.first() else {
        return false;
    };
    let program = command_basename(program).to_ascii_lowercase();
    READERS.contains(&program.as_str())
}

fn unwrap_rtk_tokens(tokens: &[String]) -> &[String] {
    let Some(first) = tokens.first() else {
        return tokens;
    };
    if command_basename(first) != "rtk" {
        return tokens;
    }

    match tokens.get(1).map(String::as_str) {
        Some("proxy") if tokens.len() > 2 => &tokens[2..],
        Some(_) if tokens.len() > 1 => &tokens[1..],
        _ => tokens,
    }
}

fn command_basename(command: &str) -> String {
    Path::new(command)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(command)
        .to_string()
}

/// Returns the resolved reference files that fall outside `skill_root_dir`.
///
/// Two supported layouts need explicit entries because the ancestor walk cannot
/// reach their targets:
///
/// * `references/` itself is a symlink (to a shared directory, say); and
/// * `references/` contains a symlink at its top level that escapes the skill.
///
/// The common case -- a regular `references/` directory whose top-level entries
/// are regular files or directories -- returns after one shallow `readdir`,
/// with no recursion and no `stat` per file.
///
/// Deliberate boundary: a symlink nested *deeper* than the top level of a
/// regular `references/` tree is not detected, so a target outside the skill
/// directory reached that way is not indexed. Detecting it would require
/// recursing every reference tree on every cold load, which is exactly the cost
/// this change removes. References are documentation that the loader itself
/// never traverses for discovery, so this is accepted and documented rather
/// than silently assumed.
fn escaped_reference_files(
    skill_dir: &AbsolutePathBuf,
    skill_root_dir: &AbsolutePathBuf,
) -> Vec<AbsolutePathBuf> {
    let references_dir = skill_dir.join("references");
    let Ok(root_metadata) = fs::symlink_metadata(references_dir.as_path()) else {
        return Vec::new();
    };
    let root_is_symlink = root_metadata.file_type().is_symlink();

    let Ok(entries) = fs::read_dir(references_dir.as_path()) else {
        return Vec::new();
    };
    let mut has_symlink_entry = false;
    for entry in entries.flatten() {
        if entry
            .file_type()
            .is_ok_and(|file_type| file_type.is_symlink())
        {
            has_symlink_entry = true;
            break;
        }
    }

    if !root_is_symlink && !has_symlink_entry {
        return Vec::new();
    }

    let mut visited = std::collections::HashSet::new();
    collect_escaped_reference_files(references_dir.as_path(), skill_root_dir, &mut visited)
}

/// Counts recursive enumeration entries. Test-only: lets the regression tests
/// assert that a regular `references/` tree is never walked. Thread-local so
/// concurrently running tests cannot pollute each other's counts.
#[cfg(test)]
thread_local! {
    pub(crate) static REFERENCE_ENUMERATION_CALLS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn reference_enumeration_calls() -> usize {
    REFERENCE_ENUMERATION_CALLS.with(std::cell::Cell::get)
}

fn collect_escaped_reference_files(
    path: &Path,
    skill_root_dir: &AbsolutePathBuf,
    visited: &mut std::collections::HashSet<std::path::PathBuf>,
) -> Vec<AbsolutePathBuf> {
    #[cfg(test)]
    REFERENCE_ENUMERATION_CALLS.with(|calls| calls.set(calls.get() + 1));
    // Symlinks may form cycles (`references -> ..`). The old implementation
    // looped forever here; stop on the first repeat instead.
    let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    if !visited.insert(canonical) {
        return Vec::new();
    }
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(path) else {
        return files;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        let file_type = entry.file_type().ok();
        let is_dir = file_type
            .as_ref()
            .map_or_else(|| path.is_dir(), fs::FileType::is_dir);
        let is_file = file_type
            .as_ref()
            .map_or_else(|| path.is_file(), std::fs::FileType::is_file);
        let is_symlink = file_type
            .as_ref()
            .map_or_else(|| path.is_symlink(), std::fs::FileType::is_symlink);

        if is_symlink {
            let target = AbsolutePathBuf::try_from(path.clone())
                .ok()
                .map(|path| canonicalize_if_exists(&path));
            let target_path = target
                .as_ref()
                .map_or_else(|| path.as_path(), AbsolutePathBuf::as_path);
            match fs::metadata(target_path) {
                Ok(metadata) if metadata.is_dir() => {
                    files.extend(collect_escaped_reference_files(
                        target_path,
                        skill_root_dir,
                        visited,
                    ));
                }
                Ok(metadata) if metadata.is_file() => {
                    if let Some(target) = target
                        && !target.as_path().starts_with(skill_root_dir.as_path())
                    {
                        files.push(target);
                    }
                }
                _ => {}
            }
            continue;
        }

        if is_dir {
            files.extend(collect_escaped_reference_files(
                path.as_path(),
                skill_root_dir,
                visited,
            ));
        } else if is_file && let Ok(path) = AbsolutePathBuf::try_from(path) {
            let resolved = canonicalize_if_exists(&path);
            if !resolved.as_path().starts_with(skill_root_dir.as_path()) {
                files.push(resolved);
            }
        }
    }

    files
}

fn canonicalize_if_exists(path: &AbsolutePathBuf) -> AbsolutePathBuf {
    path.canonicalize().unwrap_or_else(|_| path.clone())
}

#[cfg(test)]
#[path = "invocation_utils_tests.rs"]
mod tests;
