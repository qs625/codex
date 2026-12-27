use std::ffi::OsStr;
use std::fs::FileTimes;
use std::fs::OpenOptions;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::time::SystemTime;

use chrono::DateTime;
use chrono::Utc;
use git_info::GitSha;
use protocol::ThreadId;
use protocol::protocol::AskForApproval;
use protocol::protocol::GitInfo;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadMemoryMode;
use rollout::RolloutConfig;
use rollout::ThreadItem;
use rollout::find_archived_thread_path_by_id_str;
use rollout::find_thread_path_by_id_str;
use rollout::resolve_current_segment_path;
use rollout_api::ARCHIVED_SESSIONS_SUBDIR;
use state::ThreadMetadata;

use super::LocalThreadStore;
use crate::StoredThread;
use crate::ThreadStoreError;
use crate::ThreadStoreResult;

const MAX_FLAT_SEGMENT_MANIFEST_ENTRIES: usize = 1024;

pub(super) fn local_thread_cwd(
    cwd: Option<PathBuf>,
) -> ThreadStoreResult<PathBuf> {
    cwd.ok_or_else(|| ThreadStoreError::InvalidRequest {
        message: "local thread store requires a cwd".to_string(),
    })
}

pub(super) fn rollout_config_for_metadata(
    store: &LocalThreadStore,
    metadata: &thread_store_api::ThreadPersistenceMetadata,
    cwd: PathBuf,
) -> RolloutConfig {
    RolloutConfig {
        codex_home: store.config.codex_home.clone(),
        sqlite_home: store.config.sqlite_home.clone(),
        cwd,
        model_provider_id: metadata.model_provider.clone(),
        generate_memories: matches!(metadata.memory_mode, ThreadMemoryMode::Enabled),
    }
}

pub(super) fn scoped_rollout_path(
    root: PathBuf,
    rollout_path: &Path,
    root_name: &str,
) -> ThreadStoreResult<PathBuf> {
    let canonical_root =
        std::fs::canonicalize(&root).map_err(|err| ThreadStoreError::Internal {
            message: format!(
                "failed to resolve {root_name} directory `{}`: {err}",
                root.display()
            ),
        })?;
    let canonical_rollout_path =
        std::fs::canonicalize(rollout_path).map_err(|_| ThreadStoreError::InvalidRequest {
            message: format!(
                "rollout path `{}` must be in {root_name} directory",
                rollout_path.display()
            ),
        })?;
    if canonical_rollout_path.starts_with(&canonical_root) {
        Ok(canonical_rollout_path)
    } else {
        Err(ThreadStoreError::InvalidRequest {
            message: format!(
                "rollout path `{}` must be in {root_name} directory",
                rollout_path.display()
            ),
        })
    }
}

pub(super) fn rollout_path_is_archived(codex_home: &Path, path: &Path) -> bool {
    path.starts_with(codex_home.join(ARCHIVED_SESSIONS_SUBDIR))
        || path
            .components()
            .any(|component| component.as_os_str() == OsStr::new(ARCHIVED_SESSIONS_SUBDIR))
}

/// A rollout path found through the metadata index or the filesystem fallback.
pub(super) struct ResolvedRolloutPath {
    pub(super) path: PathBuf,
    pub(super) archived: bool,
}

/// Locate a thread's rollout without consulting a live recorder.
///
/// `skip_active_search` lets callers that already know the live path is gone
/// avoid a guaranteed-miss scan of the active sessions tree while still
/// checking the archived collection.
pub(super) async fn find_rollout_path_for_thread(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    include_archived: bool,
    skip_active_search: bool,
) -> ThreadStoreResult<Option<ResolvedRolloutPath>> {
    let state_db_ctx = store.state_db().await;
    if !skip_active_search {
        let active_path = find_thread_path_by_id_str(
            store.config.codex_home.as_path(),
            &thread_id.to_string(),
            state_db_ctx.as_deref(),
        )
        .await
        .map_err(|err| ThreadStoreError::InvalidRequest {
            message: format!("failed to locate thread id {thread_id}: {err}"),
        })?;
        if let Some(path) = active_path {
            let path = resolve_current_segment_path(path.as_path())
                .await
                .unwrap_or(path);
            return Ok(Some(ResolvedRolloutPath {
                path,
                archived: false,
            }));
        }
    }

    if include_archived {
        let archived_path = find_archived_thread_path_by_id_str(
            store.config.codex_home.as_path(),
            &thread_id.to_string(),
            state_db_ctx.as_deref(),
        )
        .await
        .map_err(|err| ThreadStoreError::InvalidRequest {
            message: format!("failed to locate archived thread id {thread_id}: {err}"),
        })?;
        return Ok(match archived_path {
            Some(path) => {
                let path = resolve_current_segment_path(path.as_path())
                    .await
                    .unwrap_or(path);
                Some(ResolvedRolloutPath {
                    path,
                    archived: true,
                })
            }
            None => None,
        });
    }

    Ok(None)
}

pub(super) fn thread_metadata_read_error(
    thread_id: ThreadId,
    err: impl std::fmt::Display,
) -> ThreadStoreError {
    ThreadStoreError::Internal {
        message: format!("failed to read thread metadata for {thread_id}: {err}"),
    }
}

pub(super) fn thread_metadata_update_error(
    thread_id: ThreadId,
    err: impl std::fmt::Display,
) -> ThreadStoreError {
    ThreadStoreError::Internal {
        message: format!("failed to update thread metadata for {thread_id}: {err}"),
    }
}

pub(super) fn thread_not_found_error(thread_id: ThreadId) -> ThreadStoreError {
    ThreadStoreError::InvalidRequest {
        message: format!("thread not found: {thread_id}"),
    }
}

pub(super) fn matching_rollout_file_name(
    rollout_path: &Path,
    thread_id: ThreadId,
    display_path: &Path,
) -> ThreadStoreResult<std::ffi::OsString> {
    let container_path = movable_rollout_path(rollout_path);
    let Some(file_name) = container_path.file_name().map(OsStr::to_owned) else {
        return Err(ThreadStoreError::InvalidRequest {
            message: format!(
                "rollout path `{}` missing file name",
                display_path.display()
            ),
        });
    };
    let file_name_text = file_name.to_string_lossy();
    // Names no longer end with the thread id: a thread directory may carry
    // `__<role>__<path>` suffixes. Parse the id embedded in the name instead.
    let parsed_id = rollout::parse_uuid_from_rollout_name(file_name_text.as_ref());
    if parsed_id.is_some_and(|uuid| uuid.to_string() == thread_id.to_string()) {
        Ok(file_name)
    } else {
        Err(ThreadStoreError::InvalidRequest {
            message: format!(
                "rollout path `{}` does not match thread id {thread_id}",
                display_path.display()
            ),
        })
    }
}

pub(super) fn move_rollout_collection(
    rollout_path: &Path,
    destination_dir: &Path,
    thread_id: ThreadId,
) -> ThreadStoreResult<PathBuf> {
    let movable_path = movable_rollout_path(rollout_path);
    let file_name = matching_rollout_file_name(rollout_path, thread_id, rollout_path)?;
    let input_is_directory_container = rollout_path.is_dir();
    if rollout_path_is_directory_layout(rollout_path) {
        let moved_container_path = destination_dir.join(&file_name);
        std::fs::rename(&movable_path, &moved_container_path).map_err(|err| {
            ThreadStoreError::Internal {
                message: format!("failed to move rollout collection: {err}"),
            }
        })?;
        if input_is_directory_container {
            return Ok(head_path_for_directory_container(
                moved_container_path.as_path(),
            ));
        }
        return Ok(rollout::rollout_path_after_moving_container(
            rollout_path,
            moved_container_path.as_path(),
        ));
    }

    let related_paths = related_flat_rollout_paths(movable_path.as_path())?;
    let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
    for source_path in related_paths {
        if !source_path.exists() {
            continue;
        }
        let Some(source_file_name) = source_path.file_name() else {
            continue;
        };
        let destination_path = destination_dir.join(source_file_name);
        if let Err(err) = std::fs::rename(&source_path, &destination_path) {
            // Roll back the files already moved so a failed collection move
            // does not leave a half-archived rollout behind.
            for (moved_from, moved_to) in moved.iter().rev() {
                if let Err(rollback_err) = std::fs::rename(moved_to, moved_from) {
                    tracing::warn!(
                        "failed to roll back moved rollout file `{}` -> `{}`: {rollback_err}",
                        moved_to.display(),
                        moved_from.display()
                    );
                }
            }
            return Err(ThreadStoreError::Internal {
                message: format!("failed to move rollout collection: {err}"),
            });
        }
        moved.push((source_path, destination_path));
    }

    let moved_file_name = rollout_path
        .file_name()
        .map(OsStr::to_owned)
        .unwrap_or(file_name);
    let moved_path = destination_dir.join(moved_file_name);
    Ok(moved_path)
}

fn movable_rollout_path(rollout_path: &Path) -> PathBuf {
    let container_path = rollout::rollout_container_path(rollout_path);
    if container_path != rollout_path {
        return container_path;
    }
    let Some(file_stem) = rollout_path.file_stem().and_then(|stem| stem.to_str()) else {
        return rollout_path.to_path_buf();
    };
    let Some((base_stem, _compact_suffix)) = file_stem.split_once(".compact-") else {
        return rollout_path.to_path_buf();
    };
    rollout_path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(format!("{base_stem}.jsonl"))
}

fn rollout_path_is_directory_layout(rollout_path: &Path) -> bool {
    rollout_path.is_dir() || rollout::rollout_container_path(rollout_path) != rollout_path
}

fn head_path_for_directory_container(container: &Path) -> PathBuf {
    let manifest_path = rollout::segment_manifest_path_for_rollout(container);
    if let Ok(text) = std::fs::read_to_string(&manifest_path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(head) = value.get("head").and_then(serde_json::Value::as_str)
        && is_safe_segment_file_name(head)
    {
        return container.join(head);
    }
    rollout::directory_base_segment_path(container)
}

fn related_flat_rollout_paths(base_path: &Path) -> ThreadStoreResult<Vec<PathBuf>> {
    let mut paths = vec![base_path.to_path_buf()];
    let Some(base_file_name) = base_path.file_name().and_then(OsStr::to_str) else {
        return Ok(paths);
    };
    let Some(base_stem) = base_path.file_stem().and_then(OsStr::to_str) else {
        return Ok(paths);
    };
    let manifest_path = rollout::segment_manifest_path_for_rollout(base_path);
    if let Ok(text) = std::fs::read_to_string(&manifest_path)
        && let Ok(value) = serde_json::from_str::<serde_json::Value>(&text)
        && let Some(segments) = value.get("segments").and_then(serde_json::Value::as_array)
    {
        if segments.len() > MAX_FLAT_SEGMENT_MANIFEST_ENTRIES {
            return Err(ThreadStoreError::InvalidRequest {
                message: format!(
                    "rollout segment manifest `{}` has too many entries",
                    manifest_path.display()
                ),
            });
        }
        let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new(""));
        for segment in segments {
            let Some(segment) = segment.as_str() else {
                continue;
            };
            if !is_safe_segment_file_name(segment) {
                continue;
            }
            if !segment_belongs_to_flat_rollout(segment, base_file_name, base_stem) {
                continue;
            }
            let segment_path = base_dir.join(segment);
            if !paths.iter().any(|path| path == &segment_path) {
                paths.push(segment_path);
            }
        }
    }
    if manifest_path.exists() {
        paths.push(manifest_path);
    }
    let role_path = base_path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(format!("{base_stem}.role.md"));
    if !paths.iter().any(|path| path == &role_path) {
        paths.push(role_path);
    }
    Ok(paths)
}

fn is_safe_segment_file_name(segment: &str) -> bool {
    let path = Path::new(segment);
    !path.is_absolute()
        && path
            .components()
            .all(|component| matches!(component, Component::Normal(_)))
        && path.file_name().and_then(OsStr::to_str) == Some(segment)
}

fn segment_belongs_to_flat_rollout(segment: &str, base_file_name: &str, base_stem: &str) -> bool {
    segment == base_file_name
        || segment
            .strip_prefix(base_stem)
            .is_some_and(|suffix| suffix.starts_with(".compact-") && suffix.ends_with(".jsonl"))
}

pub(super) fn touch_modified_time(path: &Path) -> std::io::Result<()> {
    let times = FileTimes::new().set_modified(SystemTime::now());
    OpenOptions::new().append(true).open(path)?.set_times(times)
}

pub(super) fn stored_thread_from_rollout_item(
    item: ThreadItem,
    archived: bool,
    default_provider: &str,
) -> Option<StoredThread> {
    let thread_id = item
        .thread_id
        .or_else(|| thread_id_from_rollout_path(item.path.as_path()))?;
    let created_at = item
        .created_at
        .as_deref()
        .and_then(parse_rfc3339)
        .unwrap_or_else(Utc::now);
    let updated_at = item
        .updated_at
        .as_deref()
        .and_then(parse_rfc3339)
        .unwrap_or(created_at);
    let archived_at = archived.then_some(updated_at);
    let git_info = git_info_from_parts(
        item.git_sha.clone(),
        item.git_branch.clone(),
        item.git_origin_url.clone(),
    );
    let source = item.source.unwrap_or(SessionSource::Unknown);
    let preview = item
        .preview
        .clone()
        .or_else(|| item.first_user_message.clone())
        .unwrap_or_default();

    Some(StoredThread {
        thread_id,
        rollout_path: Some(item.path),
        forked_from_id: item.forked_from_id,
        preview,
        name: item.title,
        model_provider: item
            .model_provider
            .filter(|provider| !provider.is_empty())
            .unwrap_or_else(|| default_provider.to_string()),
        model: None,
        reasoning_effort: None,
        created_at,
        updated_at,
        archived_at,
        cwd: item.cwd.unwrap_or_default(),
        cli_version: item.cli_version.unwrap_or_default(),
        source,
        thread_source: item.thread_source,
        root_thread_mode: item.root_thread_mode,
        system_thread: item.system_thread,
        agent_nickname: item.agent_nickname,
        agent_role: item.agent_role,
        agent_role_description: None,
        agent_role_instructions: None,
        applied_base_instructions: None,
        agent_path: item.agent_path,
        git_info,
        approval_mode: AskForApproval::OnRequest,
        sandbox_policy: SandboxPolicy::new_read_only_policy(),
        token_usage: None,
        first_user_message: item.first_user_message,
        thread_status: item.thread_status,
        skills: Vec::new(),
        history: None,
    })
}

pub(super) fn distinct_thread_metadata_title(metadata: &ThreadMetadata) -> Option<String> {
    metadata.initialized_title()
}

pub(super) fn set_thread_name_from_title(thread: &mut StoredThread, title: String) {
    if title.trim().is_empty() {
        return;
    }
    thread.name = Some(title);
}

pub(super) fn parse_rfc3339(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|dt| dt.with_timezone(&Utc))
}

pub(super) fn git_info_from_parts(
    sha: Option<String>,
    branch: Option<String>,
    origin_url: Option<String>,
) -> Option<GitInfo> {
    if sha.is_none() && branch.is_none() && origin_url.is_none() {
        return None;
    }
    Some(GitInfo {
        commit_hash: sha.as_deref().map(GitSha::new),
        branch,
        repository_url: origin_url,
    })
}

fn thread_id_from_rollout_path(path: &Path) -> Option<ThreadId> {
    thread_id_from_rollout_name(path.file_name()?.to_str()?).or_else(|| {
        path.parent()
            .and_then(|parent| parent.file_name())
            .and_then(|name| name.to_str())
            .and_then(thread_id_from_rollout_name)
    })
}

fn thread_id_from_rollout_name(name: &str) -> Option<ThreadId> {
    let uuid = rollout::parse_uuid_from_rollout_name(name)?;
    ThreadId::from_string(&uuid.to_string()).ok()
}

#[cfg(test)]
mod tests {
    use super::is_safe_segment_file_name;
    use super::matching_rollout_file_name;
    use super::rollout_path_is_archived;
    use protocol::ThreadId;
    use std::path::Path;
    use uuid::Uuid;

    #[test]
    fn rollout_path_is_archived_accepts_archived_segment_anywhere() {
        let home = Path::new("/tmp/codex-home");
        assert!(rollout_path_is_archived(
            home,
            &home.join("archived_sessions/rollout-a.jsonl")
        ));
        assert!(rollout_path_is_archived(
            home,
            &Path::new("/external/archived_sessions/rollout-a.jsonl")
        ));
        assert!(!rollout_path_is_archived(
            home,
            &home.join("sessions/rollout-a.jsonl")
        ));
    }

    #[test]
    fn matching_rollout_file_name_accepts_role_and_path_suffix() {
        let uuid = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let name = format!("rollout-{uuid}__project-pm__self-owner");
        let path = Path::new("/tmp/sessions").join(&name);
        let matched = matching_rollout_file_name(&path, thread_id, &path)
            .expect("flat container name should match");
        assert_eq!(matched.to_string_lossy(), name);

        let other = ThreadId::from_string(&Uuid::from_u128(9).to_string()).expect("thread id");
        assert!(matching_rollout_file_name(&path, other, &path).is_err());
    }

    #[test]
    fn safe_segment_file_name_rejects_paths_outside_collection() {
        assert!(is_safe_segment_file_name("rollout.jsonl"));
        assert!(is_safe_segment_file_name("compact-000001.jsonl"));
        assert!(!is_safe_segment_file_name("../outside.jsonl"));
        assert!(!is_safe_segment_file_name("/tmp/outside.jsonl"));
        assert!(!is_safe_segment_file_name("nested/segment.jsonl"));
    }

    #[test]
    fn segment_belongs_to_flat_rollout_rejects_sibling_rollouts() {
        assert!(super::segment_belongs_to_flat_rollout(
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001",
        ));
        assert!(super::segment_belongs_to_flat_rollout(
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.compact-000001.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001",
        ));
        assert!(!super::segment_belongs_to_flat_rollout(
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000002.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.jsonl",
            "rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001",
        ));
    }

    #[test]
    fn related_flat_rollout_paths_include_role_file() {
        let base = Path::new(
            "/tmp/sessions/2025/01/03/rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.jsonl",
        );
        let paths = super::related_flat_rollout_paths(base).expect("related paths");
        assert!(paths.contains(&Path::new(
            "/tmp/sessions/2025/01/03/rollout-2025-01-03T12-00-00-00000000-0000-0000-0000-000000000001.role.md"
        ).to_path_buf()));
    }

    #[test]
    fn move_rollout_collection_rolls_back_on_partial_failure() {
        let home = tempfile::TempDir::new().expect("temp dir");
        let source_dir = home.path().join("sessions/2025/01/03");
        let destination_dir = home.path().join("archived_sessions");
        std::fs::create_dir_all(&source_dir).expect("source dir");
        std::fs::create_dir_all(&destination_dir).expect("destination dir");
        let uuid = uuid::Uuid::from_u128(777);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let base = source_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let role = source_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.role.md"));
        std::fs::write(&base, "base").expect("write base");
        std::fs::write(&role, "role").expect("write role");

        // A directory at the destination path for the role file makes the
        // second rename fail after the base rollout already moved.
        let blocking = destination_dir.join(role.file_name().expect("role name"));
        std::fs::create_dir_all(blocking.join("nested")).expect("blocking dir");

        let err = super::move_rollout_collection(base.as_path(), destination_dir.as_path(), thread_id)
            .expect_err("partial move should fail");
        assert!(format!("{err}").contains("failed to move rollout collection"));
        assert!(base.exists(), "base rollout must be restored after rollback");
        assert!(role.exists(), "role file must stay in place");
        assert!(
            !destination_dir
                .join(base.file_name().expect("base name"))
                .exists(),
            "moved base rollout must be rolled back out of the destination"
        );
    }
}
