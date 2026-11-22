use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use crate::SkillLoadOutcome;
use crate::SkillMetadata;
use codex_utils_absolute_path::AbsolutePathBuf;

// Reference trees can be deep (one real skill ships ~650 directories), and the
// walk is pure `readdir` I/O, so a small thread pool cuts the cold-load tail
// without changing what is collected. Bounded and scoped to this call: no
// global pool, and every worker is joined before returning.
const REFERENCE_WALK_THREADS: usize = 8;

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
    // Reference trees are scanned after this loop, all roots in one bounded
    // parallel pass, then folded back in skill order so attribution is
    // identical to the previous per-skill serial walk.
    let mut reference_roots: Vec<(SkillMetadata, AbsolutePathBuf)> = Vec::new();
    for skill in skills {
        let skill_doc_path = canonicalize_if_exists(&skill.path_to_skills_md);
        by_skill_doc_path.insert(skill_doc_path, skill.clone());

        if let Some(skill_dir) = skill.path_to_skills_md.parent() {
            let skill_root_dir = canonicalize_if_exists(&skill_dir);
            by_root_dir.insert(skill_root_dir, skill.clone());
            let scripts_dir = canonicalize_if_exists(&skill_dir.join("scripts"));
            by_scripts_dir.insert(scripts_dir, skill.clone());
            let references_dir = skill_dir.join("references");
            if references_dir.exists() {
                reference_roots.push((skill.clone(), references_dir));
            }
        }
    }

    if !reference_roots.is_empty() {
        let roots: Vec<PathBuf> = reference_roots
            .iter()
            .map(|(_, dir)| dir.as_path().to_path_buf())
            .collect();
        let scanned = scan_reference_roots(&roots);
        for ((skill, _), (root, scans)) in reference_roots.into_iter().zip(scanned) {
            // One clone per skill; every reference file shares it.
            let skill = skill;
            for reference_path in flatten_reference_scan(&root, &scans) {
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

fn canonicalize_if_exists(path: &AbsolutePathBuf) -> AbsolutePathBuf {
    path.canonicalize().unwrap_or_else(|_| path.clone())
}

/// One entry of a scanned reference directory, in `readdir` order.
enum ReferenceScanItem {
    /// Descend into this directory at this position (depth-first, as before).
    Dir(PathBuf),
    /// Emit this already-canonicalized file path at this position.
    File(AbsolutePathBuf),
}

type ReferenceScans = HashMap<PathBuf, Vec<ReferenceScanItem>>;

/// Collects the files under one reference tree in the original depth-first
/// order. Thin wrapper over the shared scanner, kept for the focused tests.
#[cfg(test)]
fn collect_reference_files(path: &Path) -> Vec<AbsolutePathBuf> {
    let roots = [path.to_path_buf()];
    let mut scanned = scan_reference_roots(&roots);
    let (root, scans) = scanned.remove(0);
    flatten_reference_scan(&root, &scans)
}

/// Scans several reference roots in one bounded parallel pass.
///
/// Threads are created once for the whole set instead of once per root: with
/// ~40 reference roots, per-root pools spent more time spawning threads than
/// reading directories. Each root's per-directory entry lists are bucketed back
/// to it, so callers can replay them in the original depth-first order.
fn scan_reference_roots(roots: &[PathBuf]) -> Vec<(PathBuf, ReferenceScans)> {
    let _t = std::time::Instant::now();
    // Keep both the original and canonical root: child paths are built from
    // the original root (so `strip_prefix` matches), while the emitted file
    // paths are canonicalized through the canonical root.
    let canonical_roots: Vec<Option<(PathBuf, AbsolutePathBuf)>> = roots
        .iter()
        .map(|path| {
            AbsolutePathBuf::try_from(path.clone())
                .ok()
                .and_then(|path| path.canonicalize().ok())
                .map(|canonical| (path.clone(), canonical))
        })
        .collect();
    let mut scans: Vec<ReferenceScans> = roots.iter().map(|_| ReferenceScans::new()).collect();
    // (root index, directory) for the current BFS level across all roots.
    let mut frontier: Vec<(usize, PathBuf)> = roots
        .iter()
        .enumerate()
        .map(|(index, path)| (index, path.clone()))
        .collect();

    while !frontier.is_empty() {
        let scanned: Vec<(usize, PathBuf, Vec<ReferenceScanItem>)> =
            if frontier.len() >= REFERENCE_WALK_THREADS {
                scan_frontier_parallel(&frontier, &canonical_roots)
            } else {
                frontier
                    .iter()
                    .filter_map(|(index, dir)| {
                        scan_one_reference_dir(dir, canonical_roots[*index].as_ref())
                            .map(|items| (*index, dir.clone(), items))
                    })
                    .collect()
            };

        let mut next_frontier = Vec::new();
        for (index, dir, items) in scanned {
            for item in &items {
                if let ReferenceScanItem::Dir(child) = item {
                    next_frontier.push((index, child.clone()));
                }
            }
            scans[index].insert(dir, items);
        }
        frontier = next_frontier;
    }

    roots.iter().cloned().zip(scans).collect()
}

fn scan_frontier_parallel(
    frontier: &[(usize, PathBuf)],
    canonical_roots: &[Option<(PathBuf, AbsolutePathBuf)>],
) -> Vec<(usize, PathBuf, Vec<ReferenceScanItem>)> {
    let chunk_size = frontier.len().div_ceil(REFERENCE_WALK_THREADS);
    std::thread::scope(|scope| {
        let handles: Vec<_> = frontier
            .chunks(chunk_size.max(1))
            .map(|chunk| {
                scope.spawn(move || {
                    chunk
                        .iter()
                        .filter_map(|(index, dir)| {
                            scan_one_reference_dir(dir, canonical_roots[*index].as_ref())
                                .map(|items| (*index, dir.clone(), items))
                        })
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles
            .into_iter()
            .flat_map(|handle| handle.join().unwrap_or_default())
            .collect()
    })
}

fn scan_one_reference_dir(
    path: &Path,
    canonical_root: Option<&(PathBuf, AbsolutePathBuf)>,
) -> Option<Vec<ReferenceScanItem>> {
    let entries = fs::read_dir(path).ok()?;
    let canonical_dir = canonical_root
        .and_then(|(original, canonical)| {
            path.strip_prefix(original)
                .ok()
                .map(|relative| canonical.join(relative))
        })
        .or_else(|| {
            AbsolutePathBuf::try_from(path.to_path_buf())
                .ok()
                .and_then(|path| path.canonicalize().ok())
        });
    let mut items = Vec::new();

    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let path = entry.path();
        let file_type = entry.file_type().ok();
        let is_dir = file_type
            .as_ref()
            .map_or_else(|| path.is_dir(), std::fs::FileType::is_dir);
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
                    items.push(ReferenceScanItem::Dir(target_path.to_path_buf()));
                }
                Ok(metadata) if metadata.is_file() => {
                    if let Some(target) = target {
                        items.push(ReferenceScanItem::File(target));
                    }
                }
                _ => {}
            }
            continue;
        }

        if is_dir {
            items.push(ReferenceScanItem::Dir(path));
        } else if is_file && let Ok(path) = AbsolutePathBuf::try_from(path) {
            let resolved = canonical_dir
                .as_ref()
                .and_then(|dir| AbsolutePathBuf::try_from(dir.as_path().join(&file_name)).ok());
            items.push(ReferenceScanItem::File(
                resolved.unwrap_or_else(|| canonicalize_if_exists(&path)),
            ));
        }
    }

    Some(items)
}

/// Replays the recorded per-directory entries in the original depth-first
/// order, so the returned list matches the previous serial implementation.
fn flatten_reference_scan(path: &Path, scans: &ReferenceScans) -> Vec<AbsolutePathBuf> {
    let mut files = Vec::new();
    let root = path.to_path_buf();
    let Some(root_items) = scans.get(&root) else {
        return files;
    };
    let mut stack = vec![(root_items, 0usize)];

    while let Some((items, index)) = stack.last_mut() {
        let Some(item) = items.get(*index) else {
            stack.pop();
            continue;
        };
        *index += 1;
        match item {
            ReferenceScanItem::File(file) => files.push(file.clone()),
            ReferenceScanItem::Dir(child) => {
                if let Some(child_items) = scans.get(child) {
                    stack.push((child_items, 0));
                }
            }
        }
    }

    files
}

#[cfg(test)]
#[path = "invocation_utils_tests.rs"]
mod tests;
