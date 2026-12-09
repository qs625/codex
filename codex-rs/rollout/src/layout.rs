use std::ffi::OsStr;
use std::path::Path;
use std::path::PathBuf;

use protocol::ThreadId;

/// First segment of a thread directory. Every thread is segmented from birth,
/// so the base segment shares the `compact-` naming instead of a separate
/// `rollout.jsonl`.
pub(crate) const DIRECTORY_BASE_SEGMENT_FILE: &str = "compact-000000.jsonl";
/// Base segment name used before the unified naming. Existing directories keep
/// it and must stay readable without migration.
pub(crate) const LEGACY_DIRECTORY_BASE_SEGMENT_FILE: &str = "rollout.jsonl";
pub(crate) const DIRECTORY_MANIFEST_FILE: &str = "segments.json";
pub(crate) const SESSION_CONTAINER_PREFIX: &str = "rollout-";

const ROLE_SEGMENT_MAX_LEN: usize = 40;
const PATH_SEGMENT_MAX_LEN: usize = 80;

/// Build the rollout head path for a new thread.
///
/// Threads live directly under the sessions root, one directory per thread:
/// `sessions/rollout-<uuid>__<role>__<path-slug>/compact-000000.jsonl`.
pub(crate) fn new_session_base_path(
    sessions_root: &Path,
    conversation_id: ThreadId,
    role: Option<&str>,
    agent_path: Option<&str>,
) -> PathBuf {
    sessions_root
        .join(session_container_name(conversation_id, role, agent_path))
        .join(DIRECTORY_BASE_SEGMENT_FILE)
}

/// Container name for a thread's rollout directory.
///
/// The role and agent-path suffixes are optional and omitted when they sanitize
/// to nothing, so the name degrades to `rollout-<uuid>`.
pub(crate) fn session_container_name(
    conversation_id: ThreadId,
    role: Option<&str>,
    agent_path: Option<&str>,
) -> String {
    let mut name = format!("{SESSION_CONTAINER_PREFIX}{conversation_id}");
    if let Some(role) = role.and_then(|role| sanitize_segment(role, ROLE_SEGMENT_MAX_LEN)) {
        name.push_str("__");
        name.push_str(&role);
    }
    if let Some(agent_path) =
        agent_path.and_then(|agent_path| sanitize_segment(agent_path, PATH_SEGMENT_MAX_LEN))
    {
        name.push_str("__");
        name.push_str(&agent_path);
    }
    name
}

/// Reduce an arbitrary label to an ASCII filesystem-safe slug.
///
/// Everything outside `[A-Za-z0-9_-]` becomes `-`, runs of `-` collapse, and
/// leading/trailing separators are dropped. Returns `None` when nothing is
/// left, so the caller can omit the whole segment.
fn sanitize_segment(raw: &str, max_len: usize) -> Option<String> {
    let mut sanitized = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let ch = if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            ch
        } else {
            '-'
        };
        if ch == '-' && sanitized.ends_with('-') {
            continue;
        }
        sanitized.push(ch);
    }
    let trimmed = sanitized.trim_matches('-');
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(max_len).collect();
    let truncated = truncated.trim_end_matches('-');
    (!truncated.is_empty()).then(|| truncated.to_string())
}

/// Resolve a thread directory's base segment without assuming which naming it
/// uses. New threads start at `compact-000000.jsonl`; older directories keep
/// `rollout.jsonl`. When neither exists, the legacy name is returned so callers
/// that create a fixture file still produce a valid old-layout directory.
pub fn directory_base_segment_path(container: &Path) -> PathBuf {
    let current = container.join(DIRECTORY_BASE_SEGMENT_FILE);
    if current.exists() {
        return current;
    }
    container.join(LEGACY_DIRECTORY_BASE_SEGMENT_FILE)
}

pub fn rollout_container_path(path: &Path) -> PathBuf {
    if is_directory_layout_segment_path(path) {
        path.parent().unwrap_or_else(|| Path::new("")).to_path_buf()
    } else {
        path.to_path_buf()
    }
}

pub fn rollout_path_after_moving_container(
    original_path: &Path,
    moved_container: &Path,
) -> PathBuf {
    if is_directory_layout_segment_path(original_path) {
        moved_container.join(
            original_path
                .file_name()
                .unwrap_or_else(|| OsStr::new(DIRECTORY_BASE_SEGMENT_FILE)),
        )
    } else {
        moved_container.to_path_buf()
    }
}

pub(crate) fn segment_manifest_path_for_rollout_path(path: &Path) -> PathBuf {
    if path.is_dir() || looks_like_directory_container_path(path) {
        return path.join(DIRECTORY_MANIFEST_FILE);
    }
    if is_directory_layout_segment_path(path) {
        return path
            .parent()
            .unwrap_or_else(|| Path::new(""))
            .join(DIRECTORY_MANIFEST_FILE);
    }

    let parent = path.parent().unwrap_or_else(|| Path::new(""));
    let stem = base_rollout_stem(path)
        .or_else(|| {
            path.file_stem()
                .map(|stem| stem.to_string_lossy().to_string())
        })
        .unwrap_or_else(|| "rollout".to_string());
    parent.join(format!("{stem}.segments.json"))
}

pub(crate) fn next_segment_path(current_head: &Path, next_index: usize) -> Option<PathBuf> {
    let parent = current_head.parent()?;
    if is_directory_layout_segment_path(current_head) {
        return Some(parent.join(format!("compact-{next_index:06}.jsonl")));
    }
    let base_stem = base_rollout_stem(current_head)?;
    Some(parent.join(format!("{base_stem}.compact-{next_index:06}.jsonl")))
}

/// Extract the thread id encoded in a rollout file or container name.
///
/// New names are `rollout-<uuid>__<role>__<path-slug>`: the uuid follows the
/// prefix directly and anything after it is ignored. Legacy names are
/// `rollout-<timestamp>-<uuid>` (plus optional `.compact-*` suffixes); for
/// those the first parseable uuid anywhere in the name wins.
pub fn parse_uuid_from_rollout_name(name: &str) -> Option<uuid::Uuid> {
    let core = name.strip_suffix(".jsonl").unwrap_or(name);
    let core = core.strip_prefix(SESSION_CONTAINER_PREFIX)?;
    let core = core
        .split_once(".compact-")
        .map_or(core, |(base, _compact_suffix)| base);

    if let Some(uuid) = core
        .get(..36)
        .and_then(|candidate| uuid::Uuid::parse_str(candidate).ok())
    {
        return Some(uuid);
    }

    for start in 0..core.len() {
        let end = start.saturating_add(36);
        if end > core.len() {
            break;
        }
        if let Some(candidate) = core.get(start..end)
            && let Ok(uuid) = uuid::Uuid::parse_str(candidate)
        {
            return Some(uuid);
        }
    }
    None
}

pub(crate) fn parse_uuid_from_rollout_path(path: &Path) -> Option<uuid::Uuid> {
    path.file_name()
        .and_then(|name| name.to_str())
        .and_then(parse_uuid_from_rollout_name)
        .or_else(|| {
            path.parent()
                .and_then(|parent| parent.file_name())
                .and_then(|name| name.to_str())
                .and_then(parse_uuid_from_rollout_name)
        })
}

pub(crate) fn base_rollout_stem(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_string_lossy();
    match stem.find(".compact-") {
        Some(index) => Some(stem[..index].to_string()),
        None => Some(stem.to_string()),
    }
}

pub(crate) fn is_directory_layout_segment_path(path: &Path) -> bool {
    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    let is_directory_segment_name = file_name == LEGACY_DIRECTORY_BASE_SEGMENT_FILE
        || (file_name.starts_with("compact-") && file_name.ends_with(".jsonl"));
    is_directory_segment_name
        && path
            .parent()
            .is_some_and(looks_like_directory_container_path)
}

fn looks_like_directory_container_path(path: &Path) -> bool {
    path.extension().is_none()
        && path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(SESSION_CONTAINER_PREFIX))
}

pub(crate) fn is_session_container_path(path: &Path) -> bool {
    looks_like_directory_container_path(path)
}
