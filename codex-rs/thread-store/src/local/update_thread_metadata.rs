use std::path::Path;
use std::path::PathBuf;

use chrono::Utc;
use protocol::ThreadId;
use protocol::protocol::GitInfo;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadMemoryMode;
use rollout::append_rollout_item_to_path;
use rollout::find_archived_thread_path_by_id_str;
use rollout::find_thread_path_by_id_str;
use rollout::read_session_meta_line;
use rollout::resolve_current_segment_path;
use rollout_api::ARCHIVED_SESSIONS_SUBDIR;
use state::ThreadMetadataBuilder;
use utils_absolute_path::normalize_for_path_comparison_or_original;

use super::LocalThreadStore;
use super::helpers::git_info_from_parts;
use super::live_writer;
use crate::GitInfoPatch;
use crate::ReadThreadParams;
use crate::StoredThread;
use crate::ThreadMetadataPatch;
use crate::ThreadStoreError;
use crate::ThreadStoreResult;
use crate::ThreadTitleUpdate;
use crate::ThreadTitleUpdateOutcome;
use crate::UpdateThreadMetadataParams;
use crate::local::read_thread;

struct ResolvedRolloutPath {
    path: PathBuf,
    archived: bool,
}

pub(super) async fn update_thread_metadata(
    store: &LocalThreadStore,
    params: UpdateThreadMetadataParams,
) -> ThreadStoreResult<StoredThread> {
    let thread_id = params.thread_id;
    let patch = params.patch;
    let _thread_title_guard = if patch.title.is_some() || patch.name.is_some() {
        Some(store.lock_thread_name_update(thread_id).await)
    } else {
        None
    };
    if patch.is_empty() {
        return read_thread::read_thread(
            store,
            ReadThreadParams {
                thread_id,
                include_archived: params.include_archived,
                include_history: false,
            },
        )
        .await;
    }

    let needs_rollout_compat = needs_rollout_compatibility_update(&patch);
    let updated =
        apply_metadata_update(store, thread_id, patch.clone(), params.include_archived).await?;
    if !needs_rollout_compat {
        return Ok(updated);
    }

    if live_writer::rollout_path(store, thread_id).await.is_ok() {
        live_writer::persist_thread(store, thread_id).await?;
    }
    let resolved_rollout_path =
        resolve_rollout_path(store, thread_id, params.include_archived).await?;
    let name = patch.name;
    let title = patch.title;
    let git_info = patch.git_info;
    let subscriptions = patch.subscriptions;
    let applied_base_instructions = patch.applied_base_instructions;
    if let Some(memory_mode) = patch.memory_mode {
        apply_thread_memory_mode(resolved_rollout_path.path.as_path(), thread_id, memory_mode)
            .await?;
    }
    if let Some(subscriptions) = subscriptions {
        apply_thread_subscriptions_to_rollout(
            resolved_rollout_path.path.as_path(),
            thread_id,
            subscriptions.as_slice(),
        )
        .await?;
    }
    if let Some(applied_base_instructions) = applied_base_instructions {
        apply_thread_applied_base_to_rollout(
            resolved_rollout_path.path.as_path(),
            thread_id,
            applied_base_instructions,
        )
        .await?;
    }

    let state_db_ctx = store.state_db().await;
    rollout::state_db::reconcile_rollout(
        state_db_ctx.as_deref(),
        resolved_rollout_path.path.as_path(),
        store.config.default_model_provider_id.as_str(),
        /*builder*/ None,
        &[],
        /*archived_only*/ resolved_rollout_path.archived.then_some(true),
        /*new_thread_memory_mode*/ None,
    )
    .await;

    if let Some(name) = name {
        apply_thread_name(store, thread_id, name.unwrap_or_default()).await?;
    }
    if let Some(title) = title {
        apply_thread_title_if_absent(store, thread_id, title).await?;
    }

    let resolved_git_info = match git_info {
        Some(git_info) => {
            let Some(state_db) = store.state_db().await else {
                return Err(ThreadStoreError::Internal {
                    message: format!("sqlite state db unavailable for thread {thread_id}"),
                });
            };
            let metadata =
                state_db
                    .get_thread(thread_id)
                    .await
                    .map_err(|err| ThreadStoreError::Internal {
                        message: format!(
                            "failed to read git metadata for thread {thread_id}: {err}"
                        ),
                    })?;
            let Some(metadata) = metadata else {
                return Err(ThreadStoreError::Internal {
                    message: format!("thread metadata unavailable before git update: {thread_id}"),
                });
            };
            let memory_mode = state_db
                .get_thread_memory_mode(thread_id)
                .await
                .map_err(|err| ThreadStoreError::Internal {
                    message: format!("failed to read memory mode for thread {thread_id}: {err}"),
                })?;
            let existing_git_info = git_info_from_parts(
                metadata.git_sha,
                metadata.git_branch,
                metadata.git_origin_url,
            );
            Some((
                resolve_git_info_patch(existing_git_info, git_info),
                memory_mode,
            ))
        }
        None => None,
    };
    if let Some(((sha, branch, origin_url), memory_mode)) = resolved_git_info.as_ref() {
        apply_thread_git_info_to_rollout(
            resolved_rollout_path.path.as_path(),
            thread_id,
            sha,
            branch,
            origin_url,
            memory_mode.as_deref(),
        )
        .await?;
        apply_thread_git_info(store, thread_id, sha, branch, origin_url).await?;
    }

    let mut thread = match read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id,
            include_archived: params.include_archived,
            include_history: false,
        },
    )
    .await
    {
        Ok(thread) => thread,
        Err(_) => {
            read_thread::read_thread_by_rollout_path(
                store,
                resolved_rollout_path.path,
                params.include_archived,
                /*include_history*/ false,
            )
            .await?
        }
    };
    if let Some(((sha, branch, origin_url), _memory_mode)) = resolved_git_info {
        thread.git_info = git_info_from_parts(sha, branch, origin_url);
    }
    Ok(thread)
}

/// Only derived observations can acknowledge writes without materializing a summary.
/// Decide eligibility before writing; a write failure must never fall back and replay.
pub(super) async fn persist_derived_metadata(
    store: &LocalThreadStore,
    params: UpdateThreadMetadataParams,
) -> ThreadStoreResult<()> {
    let patch = &params.patch;
    let eligible = !patch.is_empty()
        && !needs_rollout_compatibility_update(patch)
        && patch.name.is_none()
        && patch.title.is_none()
        && patch.memory_mode.is_none()
        && patch.git_info.is_none()
        && patch.subscriptions.is_none();
    if eligible && let Some(state_db) = store.state_db().await {
        let live_path = live_writer::rollout_path(store, params.thread_id).await.ok();
        return write_metadata_update(
            store, &state_db, params.thread_id, params.patch,
            params.include_archived, live_path,
        ).await;
    }
    update_thread_metadata(store, params).await.map(|_| ())
}

async fn apply_metadata_update(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    patch: ThreadMetadataPatch,
    include_archived: bool,
) -> ThreadStoreResult<StoredThread> {
    let live_rollout_path = live_writer::rollout_path(store, thread_id).await.ok();
    let state_db = store.state_db().await;
    if let Some(state_db) = state_db.as_ref() {
        write_metadata_update(store, state_db, thread_id, patch, include_archived, live_rollout_path).await?;
    }
    #[cfg(test)]
    store.metadata_projection_reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id,
            include_archived,
            include_history: false,
        },
    )
    .await
}

// The same handle selected before the write is used for every operation. The
// metadata read-modify-write is one IMMEDIATE transaction so concurrent writers
// cannot interleave a stale snapshot; follow-up rows keep their own statements.
async fn write_metadata_update(
    store: &LocalThreadStore,
    state_db: &rollout::StateDbHandle,
    thread_id: ThreadId,
    patch: ThreadMetadataPatch,
    include_archived: bool,
    live_rollout_path: Option<PathBuf>,
) -> ThreadStoreResult<()> {
    let explicit_or_live_rollout_path = patch.rollout_path.clone().or(live_rollout_path);
    let mut rollout_path_archived = explicit_or_live_rollout_path
        .as_deref()
        .is_some_and(|path| rollout_path_is_archived(store, path));
    let fallback_rollout_path = if explicit_or_live_rollout_path.is_none()
        && state_db
            .get_thread(thread_id)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to read thread metadata for {thread_id}: {err}"),
            })?
            .is_none()
    {
        let resolved = resolve_rollout_path(store, thread_id, include_archived).await?;
        rollout_path_archived = resolved.archived;
        Some(resolved.path)
    } else {
        None
    };
    let default_model_provider_id = store.config.default_model_provider_id.clone();
    let memory_mode = patch.memory_mode.clone();
    let dynamic_tools = patch.dynamic_tools.clone();
    let skills = patch.skills.clone();
    state_db
        .update_thread_metadata_atomic(
            thread_id,
            Box::new(move |existing| {
                let mut metadata = existing.unwrap_or_else(|| {
                    let created_at = patch
                        .created_at
                        .or(patch.updated_at)
                        .unwrap_or_else(Utc::now);
                    let mut builder = ThreadMetadataBuilder::new(
                        thread_id,
                        explicit_or_live_rollout_path
                            .clone()
                            .or_else(|| fallback_rollout_path.clone())
                            .unwrap_or_default(),
                        created_at,
                        patch.source.clone().unwrap_or(SessionSource::Unknown),
                    );
                    builder.model_provider = patch.model_provider.clone();
                    builder.thread_source = patch.thread_source.flatten();
                    builder.agent_nickname = patch.agent_nickname.clone().flatten();
                    builder.agent_role = patch.agent_role.clone().flatten();
                    builder.agent_role_description =
                        patch.agent_role_description.clone().flatten();
                    builder.agent_role_instructions =
                        patch.agent_role_instructions.clone().flatten();
                    builder.applied_base_instructions =
                        patch.applied_base_instructions.clone().flatten();
                    builder.cwd = patch
                        .cwd
                        .clone()
                        .map(normalize_for_path_comparison_or_original)
                        .unwrap_or_default();
                    builder.cli_version = patch.cli_version.clone();
                    let mut metadata =
                        builder.build(default_model_provider_id.as_str());
                    if rollout_path_archived {
                        metadata.archived_at = Some(metadata.updated_at);
                    }
                    metadata
                });
                if let Some(rollout_path) =
                    explicit_or_live_rollout_path.or(fallback_rollout_path)
                {
                    metadata.rollout_path = rollout_path;
                }
                if let Some(preview) = patch.preview {
                    metadata.preview = Some(preview);
                }
                if let Some(name) = patch.name {
                    metadata.title = name.unwrap_or_default();
                }
                // A run config normally derives the model columns, and then wins over any
                // explicit model fields in the same patch. In column-only mode the run
                // config touches just its own column, so explicit model fields still apply.
                // `model_columns_authoritative` additionally lets that mode clear
                // `reasoning_effort`, which a plain `None` cannot express.
                let derive_model_columns_from_run_config =
                    patch.run_config.is_some()
                        && patch.run_config_patch_mode.is_derive_model_columns();
                let run_config_present = patch.run_config.is_some();
                if let Some(run_config) = patch.run_config {
                    if derive_model_columns_from_run_config {
                        metadata.model_provider = run_config.model_provider.clone();
                        metadata.model = Some(run_config.model.clone());
                        metadata.reasoning_effort = run_config.reasoning_effort.clone();
                    }
                    metadata.run_config = Some(run_config);
                }
                if !derive_model_columns_from_run_config {
                    if let Some(model_provider) = patch.model_provider {
                        metadata.model_provider = model_provider;
                    }
                    if let Some(model) = patch.model {
                        metadata.model = Some(model);
                    }
                    if patch.model_columns_authoritative && run_config_present {
                        metadata.reasoning_effort = patch.reasoning_effort;
                    } else if let Some(reasoning_effort) = patch.reasoning_effort {
                        metadata.reasoning_effort = Some(reasoning_effort);
                    }
                }
                if let Some(created_at) = patch.created_at {
                    metadata.created_at = created_at;
                }
                if let Some(updated_at) = patch.updated_at {
                    metadata.updated_at = updated_at;
                }
                if let Some(source) = patch.source {
                    metadata.source = enum_to_string(&source);
                }
                if let Some(thread_source) = patch.thread_source {
                    metadata.thread_source = thread_source;
                }
                if let Some(root_thread_mode) = patch.root_thread_mode {
                    metadata.root_thread_mode = Some(root_thread_mode);
                }
                if let Some(system_thread) = patch.system_thread {
                    metadata.system_thread = Some(system_thread);
                }
                if let Some(agent_nickname) = patch.agent_nickname {
                    metadata.agent_nickname = agent_nickname;
                }
                if let Some(agent_role) = patch.agent_role {
                    metadata.agent_role = agent_role;
                }
                if let Some(agent_role_description) = patch.agent_role_description {
                    metadata.agent_role_description = agent_role_description;
                }
                if let Some(agent_role_instructions) = patch.agent_role_instructions {
                    metadata.agent_role_instructions = agent_role_instructions;
                }
                if let Some(applied_base_instructions) = patch.applied_base_instructions {
                    metadata.applied_base_instructions = applied_base_instructions;
                }
                if let Some(cwd) = patch.cwd {
                    metadata.cwd = normalize_for_path_comparison_or_original(cwd);
                }
                if let Some(cli_version) = patch.cli_version {
                    metadata.cli_version = cli_version;
                }
                if let Some(approval_mode) = patch.approval_mode {
                    metadata.approval_mode = enum_to_string(&approval_mode);
                }
                if let Some(sandbox_policy) = patch.sandbox_policy {
                    metadata.sandbox_policy = enum_to_string(&sandbox_policy);
                }
                if let Some(token_usage) = patch.token_usage {
                    metadata.tokens_used = token_usage.total_tokens.max(0);
                }
                if let Some(first_user_message) = patch.first_user_message {
                    metadata.first_user_message = Some(first_user_message);
                }
                if let Some(subscriptions) = patch.subscriptions {
                    metadata.subscriptions = Some(subscriptions);
                }
                if let Some(git_info) = patch.git_info {
                    let existing_git_info = git_info_from_parts(
                        metadata.git_sha.clone(),
                        metadata.git_branch.clone(),
                        metadata.git_origin_url.clone(),
                    );
                    let (sha, branch, origin_url) =
                        resolve_git_info_patch(existing_git_info, git_info);
                    metadata.git_sha = sha;
                    metadata.git_branch = branch;
                    metadata.git_origin_url = origin_url;
                }
                metadata
            }),
        )
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to update thread metadata for {thread_id}: {err}"),
        })?;
    if let Some(memory_mode) = memory_mode {
        state_db
            .set_thread_memory_mode(thread_id, memory_mode_as_str(memory_mode))
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to update memory mode for {thread_id}: {err}"),
            })?;
    }
    if let Some(dynamic_tools) = dynamic_tools {
        state_db
            .persist_dynamic_tools(thread_id, Some(dynamic_tools.as_slice()))
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to update dynamic tools for {thread_id}: {err}"),
            })?;
    }
    if let Some(skills) = skills {
        state_db
            .persist_thread_skills(thread_id, Some(skills.as_slice()))
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to update thread skills for {thread_id}: {err}"),
            })?;
    }
    Ok(())
}

pub(super) async fn set_thread_title_if_absent(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    title: String,
    include_archived: bool,
) -> ThreadStoreResult<ThreadTitleUpdate> {
    let _thread_name_guard = store.lock_thread_name_update(thread_id).await;
    let resolved_rollout_path = resolve_rollout_path(store, thread_id, include_archived).await?;
    if let Some(state_db) = store.state_db().await
        && state_db
            .get_thread(thread_id)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to read thread metadata for {thread_id}: {err}"),
            })?
            .is_none()
    {
        rollout::state_db::reconcile_rollout(
            Some(state_db.as_ref()),
            resolved_rollout_path.path.as_path(),
            store.config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ resolved_rollout_path.archived.then_some(true),
            /*new_thread_memory_mode*/ None,
        )
        .await;
        if state_db
            .get_thread(thread_id)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!(
                    "failed to read reconciled thread metadata for {thread_id}: {err}"
                ),
            })?
            .is_none()
        {
            return Err(ThreadStoreError::Internal {
                message: format!("thread metadata unavailable before title update: {thread_id}"),
            });
        }
    }
    let current = read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id,
            include_archived,
            include_history: false,
        },
    )
    .await?;
    if current.root_thread_mode != Some(protocol::protocol::RootThreadMode::Chat) {
        return Ok(ThreadTitleUpdate {
            thread: current,
            outcome: ThreadTitleUpdateOutcome::AlreadyNamed,
        });
    }
    let outcome = apply_thread_title_if_absent(store, thread_id, title).await?;
    let thread = read_thread::read_thread(
        store,
        ReadThreadParams {
            thread_id,
            include_archived,
            include_history: false,
        },
    )
    .await?;
    Ok(ThreadTitleUpdate { thread, outcome })
}

fn needs_rollout_compatibility_update(patch: &ThreadMetadataPatch) -> bool {
    if patch.name.is_some() || patch.title.is_some() {
        return true;
    }
    if patch.memory_mode.is_none()
        && patch.git_info.is_none()
        && patch.subscriptions.is_none()
        && patch.applied_base_instructions.is_none()
    {
        return false;
    }
    !has_observed_metadata_facts(patch)
}

fn has_observed_metadata_facts(patch: &ThreadMetadataPatch) -> bool {
    patch.rollout_path.is_some()
        || patch.preview.is_some()
        || patch.title.is_some()
        || patch.model_provider.is_some()
        || patch.model.is_some()
        || patch.reasoning_effort.is_some()
        || patch.run_config.is_some()
        || patch.created_at.is_some()
        || patch.source.is_some()
        || patch.thread_source.is_some()
        || patch.root_thread_mode.is_some()
        || patch.system_thread.is_some()
        || patch.agent_nickname.is_some()
        || patch.agent_role.is_some()
        || patch.agent_role_description.is_some()
        || patch.agent_role_instructions.is_some()
        || patch.agent_path.is_some()
        || patch.cwd.is_some()
        || patch.cli_version.is_some()
        || patch.approval_mode.is_some()
        || patch.sandbox_policy.is_some()
        || patch.token_usage.is_some()
        || patch.first_user_message.is_some()
        || patch.dynamic_tools.is_some()
        || patch.skills.is_some()
}

fn enum_to_string<T: serde::Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(value)) => value,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

async fn apply_thread_git_info(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    sha: &Option<String>,
    branch: &Option<String>,
    origin_url: &Option<String>,
) -> ThreadStoreResult<()> {
    let Some(state_db) = store.state_db().await else {
        return Err(ThreadStoreError::Internal {
            message: format!("sqlite state db unavailable for thread {thread_id}"),
        });
    };
    let updated = state_db
        .update_thread_git_info(
            thread_id,
            Some(sha.as_deref()),
            Some(branch.as_deref()),
            Some(origin_url.as_deref()),
        )
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to update git metadata for thread {thread_id}: {err}"),
        })?;
    if updated {
        Ok(())
    } else {
        Err(ThreadStoreError::Internal {
            message: format!("thread metadata disappeared before update completed: {thread_id}"),
        })
    }
}

fn resolve_git_info_patch(
    existing: Option<GitInfo>,
    git_info: GitInfoPatch,
) -> (Option<String>, Option<String>, Option<String>) {
    let (existing_sha, existing_branch, existing_origin_url) = match existing {
        Some(info) => (
            info.commit_hash.map(|sha| sha.0),
            info.branch,
            info.repository_url,
        ),
        None => (None, None, None),
    };
    let sha = git_info.sha.unwrap_or(existing_sha);
    let branch = git_info.branch.unwrap_or(existing_branch);
    let origin_url = git_info.origin_url.unwrap_or(existing_origin_url);
    (sha, branch, origin_url)
}

async fn apply_thread_git_info_to_rollout(
    rollout_path: &Path,
    thread_id: ThreadId,
    sha: &Option<String>,
    branch: &Option<String>,
    origin_url: &Option<String>,
    memory_mode: Option<&str>,
) -> ThreadStoreResult<()> {
    let mut session_meta =
        read_session_meta_line(rollout_path)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to set thread git metadata: {err}"),
            })?;
    if session_meta.meta.id != thread_id {
        return Err(ThreadStoreError::Internal {
            message: format!(
                "failed to set thread git metadata: rollout session metadata id mismatch: expected {thread_id}, found {}",
                session_meta.meta.id
            ),
        });
    }

    session_meta.git = Some(GitInfo {
        commit_hash: sha.as_deref().map(git_info::GitSha::new),
        branch: branch.clone(),
        repository_url: origin_url.clone(),
    });
    session_meta.meta.memory_mode = memory_mode.map(str::to_string);
    append_rollout_item_to_path(rollout_path, &RolloutItem::SessionMeta(session_meta))
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set thread git metadata: {err}"),
        })
}

async fn apply_thread_name(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    name: String,
) -> ThreadStoreResult<()> {
    let Some(state_db) = store.state_db().await else {
        // No-op rename: without SQLite there is no durable title store. The
        // file-backed fallback intentionally drops the name rather than
        // recreating the legacy `session_index.jsonl` sidecar. Callers see
        // `Ok(())` but the name is not persisted anywhere.
        return Ok(());
    };
    let updated = state_db
        .update_thread_title(thread_id, &name)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set thread name: {err}"),
        })?;
    if !updated {
        return Err(ThreadStoreError::Internal {
            message: format!("thread metadata unavailable before name update: {thread_id}"),
        });
    }
    Ok(())
}

async fn apply_thread_title_if_absent(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    title: String,
) -> ThreadStoreResult<ThreadTitleUpdateOutcome> {
    // Titles are durable only in SQLite (`threads.title`). Without SQLite there
    // is no title store, so this is a graceful no-op instead of the legacy
    // `session_index.jsonl` append.
    let Some(state_db) = store.state_db().await else {
        return Ok(ThreadTitleUpdateOutcome::AlreadyNamed);
    };
    let applied = state_db
        .set_thread_title_if_absent(thread_id, &title)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set initial thread name: {err}"),
        })?;
    if !applied {
        return Ok(ThreadTitleUpdateOutcome::AlreadyNamed);
    }
    let persisted_title = state_db
        .get_thread(thread_id)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to read initial thread name: {err}"),
        })?
        .map(|metadata| metadata.title)
        .filter(|name| !name.trim().is_empty());
    if persisted_title.as_deref() != Some(title.as_str()) {
        return Ok(ThreadTitleUpdateOutcome::AlreadyNamed);
    }
    Ok(ThreadTitleUpdateOutcome::Applied)
}

async fn apply_thread_memory_mode(
    rollout_path: &Path,
    thread_id: ThreadId,
    memory_mode: ThreadMemoryMode,
) -> ThreadStoreResult<()> {
    let mut session_meta =
        read_session_meta_line(rollout_path)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to set thread memory mode: {err}"),
            })?;
    if session_meta.meta.id != thread_id {
        return Err(ThreadStoreError::Internal {
            message: format!(
                "failed to set thread memory mode: rollout session metadata id mismatch: expected {thread_id}, found {}",
                session_meta.meta.id
            ),
        });
    }

    // Memory-mode updates should not modify git metadata. The rollout replay
    // code will preserve the latest prior git marker when this field is absent.
    session_meta.git = None;
    session_meta.meta.memory_mode = Some(memory_mode_as_str(memory_mode).to_string());
    append_rollout_item_to_path(rollout_path, &RolloutItem::SessionMeta(session_meta))
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set thread memory mode: {err}"),
        })
}

async fn apply_thread_subscriptions_to_rollout(
    rollout_path: &Path,
    thread_id: ThreadId,
    subscriptions: &[protocol::subscriptions::PersistedSubscription],
) -> ThreadStoreResult<()> {
    let mut session_meta =
        read_session_meta_line(rollout_path)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to set thread subscriptions: {err}"),
            })?;
    if session_meta.meta.id != thread_id {
        return Err(ThreadStoreError::Internal {
            message: format!(
                "failed to set thread subscriptions: rollout session metadata id mismatch: expected {thread_id}, found {}",
                session_meta.meta.id
            ),
        });
    }

    session_meta.meta.subscriptions = Some(subscriptions.to_vec());
    append_rollout_item_to_path(rollout_path, &RolloutItem::SessionMeta(session_meta))
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set thread subscriptions: {err}"),
        })
}

async fn apply_thread_applied_base_to_rollout(
    rollout_path: &Path,
    thread_id: ThreadId,
    applied_base_instructions: Option<String>,
) -> ThreadStoreResult<()> {
    let Some(applied_base_instructions) = applied_base_instructions
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
    else {
        return Ok(());
    };
    let mut session_meta = read_session_meta_line(rollout_path)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set applied base instructions: {err}"),
        })?;
    if session_meta.meta.id != thread_id {
        return Err(ThreadStoreError::Internal {
            message: format!(
                "failed to set applied base instructions: rollout session metadata id mismatch: expected {thread_id}, found {}",
                session_meta.meta.id
            ),
        });
    }
    session_meta.meta.base_instructions = Some(protocol::models::BaseInstructions {
        text: applied_base_instructions,
    });
    append_rollout_item_to_path(rollout_path, &RolloutItem::SessionMeta(session_meta))
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to set applied base instructions: {err}"),
        })
}

fn memory_mode_as_str(mode: ThreadMemoryMode) -> &'static str {
    match mode {
        ThreadMemoryMode::Enabled => "enabled",
        ThreadMemoryMode::Disabled => "disabled",
    }
}

async fn resolve_rollout_path(
    store: &LocalThreadStore,
    thread_id: ThreadId,
    include_archived: bool,
) -> ThreadStoreResult<ResolvedRolloutPath> {
    if let Ok(path) = live_writer::rollout_path(store, thread_id).await {
        let archived = rollout_path_is_archived(store, path.as_path());
        return Ok(ResolvedRolloutPath { path, archived });
    }

    let state_db_ctx = store.state_db().await;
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
        return Ok(ResolvedRolloutPath {
            path,
            archived: false,
        });
    }
    if !include_archived {
        return Err(ThreadStoreError::InvalidRequest {
            message: format!("thread not found: {thread_id}"),
        });
    }
    let archived_path = find_archived_thread_path_by_id_str(
        store.config.codex_home.as_path(),
        &thread_id.to_string(),
        state_db_ctx.as_deref(),
    )
    .await
    .map_err(|err| ThreadStoreError::InvalidRequest {
        message: format!("failed to locate archived thread id {thread_id}: {err}"),
    })?;
    let Some(path) = archived_path else {
        return Err(ThreadStoreError::InvalidRequest {
            message: format!("thread not found: {thread_id}"),
        });
    };
    let path = resolve_current_segment_path(path.as_path())
        .await
        .unwrap_or(path);
    Ok(ResolvedRolloutPath {
        path,
        archived: true,
    })
}

fn rollout_path_is_archived(store: &LocalThreadStore, path: &Path) -> bool {
    path.starts_with(store.config.codex_home.join(ARCHIVED_SESSIONS_SUBDIR))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use protocol::subscriptions::PersistedSubscription;
    use serde_json::Value;
    use serde_json::json;
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;
    use crate::GitInfoPatch;
    use crate::ListThreadsParams;
    use crate::ResumeThreadParams;
    use crate::SortDirection;
    use crate::ThreadEventPersistenceMode;
    use crate::ThreadMetadataPatch;
    use crate::ThreadPersistenceMetadata;
    use crate::ThreadSortKey;
    use crate::ThreadStore;
    use crate::local::LocalThreadStore;
    use crate::local::test_support::test_config;
    use crate::local::test_support::write_archived_session_file;
    use crate::local::test_support::write_chat_session_file;
    use crate::local::test_support::write_session_file;

    async fn derived_ack_fixture(large: bool) -> (TempDir, LocalThreadStore, UpdateThreadMetadataParams, PathBuf) {
        let home = TempDir::new().unwrap();
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(1);
        let thread_id = ThreadId::from_string(&uuid.to_string()).unwrap();
        let path = write_session_file(home.path(), "2025-01-03T14-00-00", uuid).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        let normalized = text.lines().map(|line| {
            let mut value: Value = serde_json::from_str(line).unwrap();
            value["timestamp"] = json!("2025-01-03T14:00:00Z");
            if value["type"] == "session_meta" {
                value["payload"]["cwd"] = json!("/tmp/synthetic");
                value["payload"]["timestamp"] = json!("2025-01-03T14:00:00Z");
            }
            value.to_string() + "\n"
        }).collect::<String>();
        std::fs::write(&path, normalized).unwrap();
        if large {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new().append(true).open(&path).unwrap();
            for _ in 0..9 {
                for record in [
                    json!({"timestamp":"2026-11-18T00:00:00Z","type":"turn_context",
                        "payload":{"cwd":"/tmp/synthetic","approval_policy":"never",
                        "sandbox_policy":{"type":"danger-full-access"},"model":"synthetic","summary":"auto"}}),
                    json!({"timestamp":"2026-11-18T00:00:00Z","type":"response_item",
                        "payload":{"type":"message","role":"assistant",
                        "content":[{"type":"output_text","text":"x".repeat(65536)}]}}),
                ] {
                    let line = serde_json::to_string(&record).unwrap();
                    serde_json::from_str::<protocol::protocol::RolloutLine>(&line).unwrap();
                    writeln!(file, "{line}").unwrap();
                }
            }
        }
        let db = state::StateRuntime::init(config.sqlite_home.clone(), config.default_model_provider_id.clone()).await.unwrap();
        let store = LocalThreadStore::new(config, Some(db));
        let params = UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                model: Some("synthetic".to_owned()),
                updated_at: Some(chrono::DateTime::parse_from_rfc3339("2026-11-18T00:00:00Z").unwrap().with_timezone(&Utc)),
                dynamic_tools: Some(vec![protocol::dynamic_tools::DynamicToolSpec {
                    namespace: None, name: "synthetic".into(), description: "fixture".into(),
                    input_schema: json!({"type":"object"}), defer_loading: false,
                }]),
                skills: Some(vec![protocol::protocol::ThreadSkill {
                    name: "target-skill".into(), path: "/tmp/target".into(),
                    kind: protocol::protocol::ThreadSkillKind::Explicit,
                }]),
                ..Default::default()
            },
            include_archived: true,
        };
        update_thread_metadata(&store, params.clone()).await.unwrap();
        store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
        (home, store, params, path)
    }

    #[tokio::test]
    async fn derived_ack_fixed_inputs() {
        for large in [false, true] {
            let (_home, store, params, path) = derived_ack_fixture(large).await;
            // This is the only exporter. Other parallel tests never touch these files.
            if let Some(export) = std::env::var_os("MORPHEUS_DERIVED_FIXTURE_DIR") {
                std::fs::create_dir_all(&export).unwrap();
                std::fs::write(Path::new(&export).join(if large { "large-sparse.jsonl" } else { "small.jsonl" }),
                    std::fs::read(path).unwrap()).unwrap();
            }
            persist_derived_metadata(&store, params).await.unwrap();
            assert_eq!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 0);
        }
    }

    #[tokio::test]
    async fn derived_ack_same_writes_without_projection() {
        let (_home, store, mut params, _path) = derived_ack_fixture(false).await;
        let db = store.state_db().await.unwrap();
        let mut initial = db.get_thread(params.thread_id).await.unwrap().unwrap();
        initial.model = Some("initial-model".into());
        initial.updated_at -= chrono::Duration::seconds(60);
        let mut initial_tools = params.patch.dynamic_tools.clone().unwrap();
        initial_tools[0].name = "initial-tool".into();
        let mut added_tool = initial_tools[0].clone();
        added_tool.name = "new-position-tool".into();
        params.patch.dynamic_tools.as_mut().unwrap().push(added_tool);
        let mut initial_skills = params.patch.skills.clone().unwrap();
        initial_skills[0].name = "initial-skill".into();
        // Tools are insert-if-absent by position, not replaceable. Reset only this
        // temporary fixture row (FK cascades), then test a genuinely new position.
        db.delete_thread(params.thread_id).await.unwrap();
        db.upsert_thread(&initial).await.unwrap();
        db.persist_dynamic_tools(params.thread_id, Some(&initial_tools)).await.unwrap();
        db.persist_thread_skills(params.thread_id, Some(&initial_skills)).await.unwrap();
        db.set_thread_memory_mode(params.thread_id, "disabled").await.unwrap();
        update_thread_metadata(&store, params.clone()).await.unwrap();
        let expected = db.get_thread(params.thread_id).await.unwrap().unwrap();
        let tools = db.get_dynamic_tools(params.thread_id).await.unwrap();
        let skills = db.get_thread_skills(params.thread_id).await.unwrap();
        let memory = db.get_thread_memory_mode(params.thread_id).await.unwrap();
        let explicit_before = read_thread::read_thread(&store, ReadThreadParams {
            thread_id: params.thread_id, include_archived: true, include_history: false,
        }).await.unwrap();
        assert_eq!(tools.as_ref().unwrap().len(), 2);
        db.delete_thread(params.thread_id).await.unwrap();
        db.upsert_thread(&initial).await.unwrap();
        db.persist_dynamic_tools(params.thread_id, Some(&initial_tools)).await.unwrap();
        db.persist_thread_skills(params.thread_id, Some(&initial_skills)).await.unwrap();
        db.set_thread_memory_mode(params.thread_id, "disabled").await.unwrap();
        assert_ne!(db.get_dynamic_tools(params.thread_id).await.unwrap(), tools);
        assert_ne!(db.get_thread_skills(params.thread_id).await.unwrap(), skills);
        store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
        persist_derived_metadata(&store, params.clone()).await.unwrap();
        assert_eq!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert_eq!(expected, db.get_thread(params.thread_id).await.unwrap().unwrap());
        assert_eq!(tools, db.get_dynamic_tools(params.thread_id).await.unwrap());
        assert_eq!(skills, db.get_thread_skills(params.thread_id).await.unwrap());
        assert_eq!(memory, db.get_thread_memory_mode(params.thread_id).await.unwrap());
        assert_eq!(memory.as_deref(), Some("disabled"));
        let explicit_after = read_thread::read_thread(&store, ReadThreadParams {
            thread_id: params.thread_id, include_archived: true, include_history: false,
        }).await.unwrap();
        assert_eq!(serde_json::to_value(explicit_before).unwrap(), serde_json::to_value(explicit_after).unwrap());
    }

    #[tokio::test]
    async fn derived_ack_projection_failure_is_not_a_write_failure() {
        let (_home, store, mut params, path) = derived_ack_fixture(false).await;
        // Real malformed on-disk head/manifest, not a production fault-injection seam.
        std::fs::write(&path, b"invalid\n").unwrap();
        let manifest = path.with_file_name(format!("{}.segments.json", path.file_stem().unwrap().to_str().unwrap()));
        std::fs::write(manifest, b"invalid").unwrap();
        params.patch.model = Some("written-before-read-error".into());
        assert!(update_thread_metadata(&store, params.clone()).await.is_err());
        let db = store.state_db().await.unwrap();
        assert_eq!(db.get_thread(params.thread_id).await.unwrap().unwrap().model.as_deref(), Some("written-before-read-error"));
        params.patch.model = Some("acknowledged-without-read".into());
        store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
        persist_derived_metadata(&store, params.clone()).await.unwrap();
        assert_eq!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 0);
        assert_eq!(db.get_thread(params.thread_id).await.unwrap().unwrap().model.as_deref(), Some("acknowledged-without-read"));
    }

    #[tokio::test]
    async fn derived_ack_ineligible_and_write_failure_do_not_shortcut() {
        let (home, store, mut params, _path) = derived_ack_fixture(false).await;
        params.patch.title = Some("title requires original path".into());
        persist_derived_metadata(&store, params.clone()).await.unwrap();
        assert!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed) > 0);
        params.patch.title = None;
        let no_db = LocalThreadStore::new(test_config(home.path()), None);
        persist_derived_metadata(&no_db, params.clone()).await.unwrap();
        assert_eq!(no_db.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 1);
        params.thread_id = ThreadId::new();
        store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
        assert!(persist_derived_metadata(&store, params).await.is_err());
        assert_eq!(store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed), 0);
    }

    #[tokio::test]
    #[ignore]
    async fn derived_ack_paired_measurement() {
        for large in [false, true] {
            let (_home, store, params, path) = derived_ack_fixture(large).await;
            let export = std::env::var_os("MORPHEUS_DERIVED_FIXTURE_DIR").expect("pre-frozen fixtures required");
            assert_eq!(std::fs::read(Path::new(&export).join(if large { "large-sparse.jsonl" } else { "small.jsonl" })).unwrap(),
                std::fs::read(path).unwrap(), "frozen fixture changed");
            for _ in 0..5 {
                update_thread_metadata(&store, params.clone()).await.unwrap();
                persist_derived_metadata(&store, params.clone()).await.unwrap();
            }
            let mut timings = [Vec::new(), Vec::new()];
            let mut reads = [0, 0];
            for iteration in 0..40 {
                for candidate in if iteration % 2 == 0 { [0, 1] } else { [1, 0] } {
                    store.metadata_projection_reads.store(0, std::sync::atomic::Ordering::Relaxed);
                    let started = std::time::Instant::now();
                    if candidate == 0 {
                        update_thread_metadata(&store, params.clone()).await.unwrap();
                    } else {
                        persist_derived_metadata(&store, params.clone()).await.unwrap();
                    }
                    timings[candidate].push(started.elapsed().as_nanos());
                    reads[candidate] += store.metadata_projection_reads.load(std::sync::atomic::Ordering::Relaxed);
                }
            }
            assert_eq!(reads, [40, 0]);
            for values in &mut timings { values.sort_unstable(); }
            println!("derived_ack large={large} pairs=40 projection_reads={reads:?} baseline_ns_p50={} p90={} candidate_ns_p50={} p90={}",
                timings[0][20], timings[0][36], timings[1][20], timings[1][36]);
        }
    }

    #[tokio::test]
    async fn update_thread_metadata_without_state_db_drops_name_gracefully() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(301);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T14-00-00", uuid).expect("session file");

        // With no SQLite there is no durable title store: the update must not
        // panic and must not recreate the legacy session index sidecar.
        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("A sharper name".to_string())),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set thread name");

        assert_eq!(thread.name, None);
        assert!(
            !home.path().join("session_index.jsonl").exists(),
            "no session index sidecar should be written"
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_sets_memory_mode_on_active_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(302);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T14-30-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set thread memory mode");

        assert_eq!(thread.thread_id, thread_id);
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["id"], thread_id.to_string());
        assert_eq!(appended["payload"]["memory_mode"], "disabled");
        let memory_mode = runtime
            .get_thread_memory_mode(thread_id)
            .await
            .expect("thread memory mode should be readable");
        assert_eq!(memory_mode.as_deref(), Some("disabled"));
    }

    #[tokio::test]
    async fn update_thread_metadata_sets_subscriptions_on_active_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(313);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T18-45-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let subscriptions = vec![
            PersistedSubscription::EventCommand {
                subscription_id: "sub_command".to_string(),
                command: "tail -f /tmp/build.log".to_string(),
                cwd: None,
                label: Some("build".to_string()),
            },
            PersistedSubscription::EventCommand {
                subscription_id: "sub_schedule".to_string(),
                command: "tail -f log".to_string(),
                cwd: None,
                label: Some("poll".to_string()),
            },
        ];

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    subscriptions: Some(subscriptions.clone()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set thread subscriptions");

        assert_eq!(thread.thread_id, thread_id);
        let appended = last_session_meta_item_with_subscriptions(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["id"], thread_id.to_string());
        assert_eq!(
            appended["payload"]["subscriptions"],
            serde_json::to_value(&subscriptions).expect("serialize subscriptions")
        );
        let state_subscriptions = runtime
            .get_thread_subscriptions(thread_id)
            .await
            .expect("subscriptions state should be readable");
        assert_eq!(state_subscriptions, Some(subscriptions.clone()));
        let active_subscription_threads = store
            .list_thread_ids_with_active_subscriptions()
            .await
            .expect("active subscription threads should be listed");
        assert_eq!(active_subscription_threads, vec![thread_id]);

        let legacy_uuid = Uuid::from_u128(321);
        let legacy_id =
            ThreadId::from_string(&legacy_uuid.to_string()).expect("valid legacy thread id");
        let legacy_path = write_session_file(home.path(), "2025-01-03T19-25-00", legacy_uuid)
            .expect("legacy session file");
        apply_thread_subscriptions_to_rollout(
            legacy_path.as_path(),
            legacy_id,
            subscriptions.as_slice(),
        )
        .await
        .expect("legacy active snapshot should be written");
        let mixed_subscription_threads = store
            .list_thread_ids_with_active_subscriptions()
            .await
            .expect("mixed subscription threads should be listed");
        assert_eq!(mixed_subscription_threads, vec![thread_id, legacy_id]);
    }

    #[tokio::test]
    async fn update_thread_metadata_writes_empty_subscriptions_to_clear_active_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(314);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T18-50-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    subscriptions: Some(vec![PersistedSubscription::EventCommand {
                        subscription_id: "sub_command".to_string(),
                        command: "printf done".to_string(),
                        cwd: None,
                        label: None,
                    }]),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set thread subscriptions");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    subscriptions: Some(Vec::new()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("clear thread subscriptions");

        let appended = last_session_meta_item_with_subscriptions(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["id"], thread_id.to_string());
        assert_eq!(appended["payload"]["subscriptions"], serde_json::json!([]));
        let state_subscriptions = runtime
            .get_thread_subscriptions(thread_id)
            .await
            .expect("subscriptions state should be readable");
        assert_eq!(state_subscriptions, Some(Vec::new()));
        let loaded_subscriptions = store
            .read_thread_subscriptions(thread_id, /*include_archived*/ false)
            .await
            .expect("subscriptions should load");
        assert_eq!(loaded_subscriptions, Some(Vec::new()));
        let active_subscription_threads = store
            .list_thread_ids_with_active_subscriptions()
            .await
            .expect("active subscription threads should be listed");
        assert_eq!(active_subscription_threads, Vec::new());
    }

    #[tokio::test]
    async fn read_thread_subscriptions_falls_back_to_legacy_rollout_snapshot() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(315);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T18-55-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "sub_schedule".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: Some("poll".to_string()),
        }];

        apply_thread_subscriptions_to_rollout(path.as_path(), thread_id, subscriptions.as_slice())
            .await
            .expect("legacy rollout subscription snapshot should be written");

        let state_subscriptions = runtime
            .get_thread_subscriptions(thread_id)
            .await
            .expect("subscriptions state should be readable");
        assert_eq!(state_subscriptions, None);
        let loaded_subscriptions = store
            .read_thread_subscriptions(thread_id, /*include_archived*/ false)
            .await
            .expect("subscriptions should load from rollout fallback");
        assert_eq!(loaded_subscriptions, Some(subscriptions));
        let active_subscription_threads = store
            .list_thread_ids_with_active_subscriptions()
            .await
            .expect("active subscription threads should be listed from fallback");
        assert_eq!(active_subscription_threads, vec![thread_id]);
    }

    #[tokio::test]
    async fn active_subscription_listing_does_not_revive_cleared_state_from_legacy_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(316);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T19-00-00", uuid).expect("session file");
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "legacy_active".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }];
        apply_thread_subscriptions_to_rollout(path.as_path(), thread_id, subscriptions.as_slice())
            .await
            .expect("legacy active snapshot should be written");

        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.subscriptions = Some(Vec::new());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("cleared state snapshot should persist");
        let store = LocalThreadStore::new(config, Some(runtime));

        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            Vec::new()
        );
    }

    #[tokio::test]
    async fn active_subscription_listing_ignores_missing_legacy_empty_and_none_snapshots() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let empty_uuid = Uuid::from_u128(317);
        let empty_id = ThreadId::from_string(&empty_uuid.to_string()).expect("valid thread id");
        let empty_path = write_session_file(home.path(), "2025-01-03T19-05-00", empty_uuid)
            .expect("empty session file");
        apply_thread_subscriptions_to_rollout(empty_path.as_path(), empty_id, &[])
            .await
            .expect("legacy empty snapshot should be written");
        write_session_file(home.path(), "2025-01-03T19-10-00", Uuid::from_u128(318))
            .expect("missing snapshot session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));

        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            Vec::new()
        );
    }

    #[tokio::test]
    async fn active_subscription_listing_without_state_uses_only_non_archived_legacy_rollouts() {
        let home = TempDir::new().expect("temp dir");
        let active_uuid = Uuid::from_u128(319);
        let active_id = ThreadId::from_string(&active_uuid.to_string()).expect("valid thread id");
        let active_path = write_session_file(home.path(), "2025-01-03T19-15-00", active_uuid)
            .expect("active session file");
        let archived_uuid = Uuid::from_u128(320);
        let archived_id =
            ThreadId::from_string(&archived_uuid.to_string()).expect("valid thread id");
        let archived_path =
            write_archived_session_file(home.path(), "2025-01-03T19-20-00", archived_uuid)
                .expect("archived session file");
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "legacy_active".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }];
        apply_thread_subscriptions_to_rollout(
            active_path.as_path(),
            active_id,
            subscriptions.as_slice(),
        )
        .await
        .expect("active legacy snapshot should be written");
        apply_thread_subscriptions_to_rollout(
            archived_path.as_path(),
            archived_id,
            subscriptions.as_slice(),
        )
        .await
        .expect("archived legacy snapshot should be written");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);

        assert_eq!(store.read_thread_subscriptions(archived_id, false).await.unwrap(), None);
        assert_eq!(
            store.read_thread_subscriptions(archived_id, true).await.unwrap(),
            Some(subscriptions)
        );
        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            vec![active_id]
        );
    }

    /// A SQLite row whose `subscriptions` column is NULL still needs the
    /// rollout scan: NULL means "no authoritative snapshot", not "no
    /// subscriptions", and the rollout may hold a snapshot SQLite never saw.
    ///
    /// The scan count is asserted so a future "NULL means skip" shortcut fails
    /// here instead of silently dropping a restored subscription.
    #[tokio::test]
    async fn active_subscription_listing_scans_null_rows_and_keeps_rollout_snapshots() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "legacy_only".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }];

        // Two threads with an explicit NULL `subscriptions` column: one whose
        // rollout carries a snapshot, one whose rollout does not.
        let mut expected_ids = Vec::new();
        for (uuid, snapshot) in [
            (Uuid::from_u128(331), Some(subscriptions.clone())),
            (Uuid::from_u128(332), None),
        ] {
            let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
            let path =
                write_session_file(home.path(), "2025-01-03T21-00-00", uuid).expect("session file");
            if let Some(snapshot) = snapshot {
                apply_thread_subscriptions_to_rollout(
                    path.as_path(),
                    thread_id,
                    snapshot.as_slice(),
                )
                .await
                .expect("legacy snapshot should be written");
                expected_ids.push(thread_id);
            }
            let mut builder =
                ThreadMetadataBuilder::new(thread_id, path, Utc::now(), SessionSource::Cli);
            builder.model_provider = Some(config.default_model_provider_id.clone());
            builder.cwd = home.path().to_path_buf();
            builder.cli_version = Some("test_version".to_string());
            let mut metadata = builder.build(config.default_model_provider_id.as_str());
            metadata.subscriptions = None;
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("NULL subscription row should persist");
            assert_eq!(
                runtime
                    .get_thread_subscriptions(thread_id)
                    .await
                    .expect("subscriptions should be readable"),
                None,
                "the row must really be NULL, not an empty snapshot"
            );
        }

        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.subscription_rollout_scans.store(0, ordering);
        let listed = store
            .list_thread_ids_with_active_subscriptions()
            .await
            .expect("active subscription threads should list");
        assert_eq!(listed, expected_ids);
        assert_eq!(
            store.subscription_rollout_scans.load(ordering),
            2,
            "both NULL rows must still be scanned"
        );
    }

    /// A thread with no SQLite row at all is a pure legacy rollout and must
    /// keep being discovered by the scan.
    #[tokio::test]
    async fn active_subscription_listing_scans_threads_without_sqlite_rows() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(333);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T21-10-00", uuid).expect("session file");
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "rowless".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }];
        apply_thread_subscriptions_to_rollout(path.as_path(), thread_id, subscriptions.as_slice())
            .await
            .expect("legacy snapshot should be written");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        assert!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("thread lookup should work")
                .is_none(),
            "the thread must have no SQLite row for this test"
        );

        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.subscription_rollout_scans.store(0, ordering);
        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            vec![thread_id]
        );
        assert_eq!(store.subscription_rollout_scans.load(ordering), 1);
    }

    /// A SQLite row whose rollout file is gone must be skipped without error.
    ///
    /// The enumeration is driven by rollout files, so a stale row can never
    /// contribute a candidate; this pins that it neither panics nor reports a
    /// subscription. There is no `sessions/` directory at all here, so this
    /// also pins that a fresh install (state DB only, no rollouts yet)
    /// enumerates as empty instead of failing.
    #[tokio::test]
    async fn active_subscription_listing_ignores_rows_without_rollout_files() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        let uuid = Uuid::from_u128(335);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let missing_path = home.path().join("sessions/2025/01/03/missing.jsonl");
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, missing_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.subscriptions = None;
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("stale row should persist");

        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.subscription_rollout_scans.store(0, ordering);
        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("a stale row must not fail the enumeration"),
            Vec::new()
        );
        assert_eq!(
            store.subscription_rollout_scans.load(ordering),
            0,
            "a row with no rollout file must not be scanned"
        );
    }

    /// Only threads that still need a rollout scan are scanned.
    ///
    /// Before this tranche every non-archived rollout was read through the
    /// filesystem listing. Now the scan count must equal the number of
    /// non-authoritative rollouts, which is what makes the full head summary
    /// read removable.
    #[tokio::test]
    async fn active_subscription_listing_scans_only_non_authoritative_rollouts() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        // One authoritative row (explicit empty snapshot) and two plain rows.
        for (uuid, ts, authoritative) in [
            (Uuid::from_u128(336), "2025-01-03T22-00-00", true),
            (Uuid::from_u128(337), "2025-01-03T22-10-00", false),
            (Uuid::from_u128(338), "2025-01-03T22-20-00", false),
        ] {
            let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
            let path = write_session_file(home.path(), ts, uuid).expect("session file");
            let mut builder =
                ThreadMetadataBuilder::new(thread_id, path, Utc::now(), SessionSource::Cli);
            builder.model_provider = Some(config.default_model_provider_id.clone());
            builder.cwd = home.path().to_path_buf();
            builder.cli_version = Some("test_version".to_string());
            let mut metadata = builder.build(config.default_model_provider_id.as_str());
            metadata.subscriptions = authoritative.then(Vec::new);
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("row should persist");
        }

        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.subscription_rollout_scans.store(0, ordering);
        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            Vec::new()
        );
        assert_eq!(
            store.subscription_rollout_scans.load(ordering),
            2,
            "the authoritative row must be excluded from the rollout scans"
        );
    }

    /// An explicit empty array is an authoritative "cleared" snapshot: the
    /// thread is not listed and the rollout is never scanned.
    #[tokio::test]
    async fn active_subscription_listing_skips_explicit_empty_snapshot_without_scanning() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(334);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T21-20-00", uuid).expect("session file");
        // The rollout still carries an old active snapshot; the cleared SQLite
        // snapshot must win and the scan must not even run.
        let stale = vec![PersistedSubscription::EventCommand {
            subscription_id: "stale".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }];
        apply_thread_subscriptions_to_rollout(path.as_path(), thread_id, stale.as_slice())
            .await
            .expect("stale snapshot should be written");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.subscriptions = Some(Vec::new());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("cleared snapshot should persist");
        let store = LocalThreadStore::new(config, Some(runtime));

        let ordering = std::sync::atomic::Ordering::Relaxed;
        store.subscription_rollout_scans.store(0, ordering);
        assert_eq!(
            store
                .list_thread_ids_with_active_subscriptions()
                .await
                .expect("active subscription threads should list"),
            Vec::new()
        );
        assert_eq!(
            store.subscription_rollout_scans.load(ordering),
            0,
            "an authoritative empty snapshot must not trigger a rollout scan"
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_preserves_memory_mode_when_updating_git_info() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(312);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T18-30-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set memory mode");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        branch: Some(Some("feature".to_string())),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set git metadata");

        assert_eq!(
            thread.git_info.expect("git info").branch.as_deref(),
            Some("feature")
        );
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["memory_mode"], "disabled");
        assert_eq!(appended["payload"]["git"]["branch"], "feature");

        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ None,
            /*new_thread_memory_mode*/ None,
        )
        .await;
        let memory_mode = runtime
            .get_thread_memory_mode(thread_id)
            .await
            .expect("thread memory mode should be readable");
        assert_eq!(memory_mode.as_deref(), Some("disabled"));
    }

    #[tokio::test]
    async fn update_thread_metadata_uses_live_rollout_path_for_external_resume() {
        let home = TempDir::new().expect("temp dir");
        let external_home = TempDir::new().expect("external temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(307);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path = write_session_file(external_home.path(), "2025-01-03T14-45-00", uuid)
            .expect("external session file");

        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(path.clone()),
                history: None,
                include_archived: true,
                metadata: test_thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume external live thread");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set memory mode on external live thread");

        assert_eq!(thread.thread_id, thread_id);
        assert!(thread.rollout_path.is_some());
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["memory_mode"], "disabled");
    }

    #[tokio::test]
    async fn update_thread_metadata_sets_git_info() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));
        let uuid = Uuid::from_u128(309);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T17-00-00", uuid).expect("session file");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        sha: Some(Some("abc123".to_string())),
                        branch: Some(Some("main".to_string())),
                        origin_url: Some(Some("https://github.com/openai/codex".to_string())),
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set git metadata");

        let git_info = thread.git_info.expect("git info should be present");
        assert_eq!(
            git_info.commit_hash.as_ref().map(|sha| sha.0.as_str()),
            Some("abc123")
        );
        assert_eq!(git_info.branch.as_deref(), Some("main"));
        assert_eq!(
            git_info.repository_url.as_deref(),
            Some("https://github.com/openai/codex")
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_partially_updates_git_info() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));
        let uuid = Uuid::from_u128(310);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T17-30-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        sha: Some(Some("abc123".to_string())),
                        branch: Some(Some("main".to_string())),
                        origin_url: Some(Some("https://github.com/openai/codex".to_string())),
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed git metadata");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        branch: Some(Some("feature".to_string())),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("partially update git metadata");

        let git_info = thread.git_info.expect("git info should be present");
        assert_eq!(
            git_info.commit_hash.as_ref().map(|sha| sha.0.as_str()),
            Some("abc123")
        );
        assert_eq!(git_info.branch.as_deref(), Some("feature"));
        assert_eq!(
            git_info.repository_url.as_deref(),
            Some("https://github.com/openai/codex")
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_clears_git_info_fields() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let uuid = Uuid::from_u128(311);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T18-00-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        sha: Some(Some("abc123".to_string())),
                        branch: Some(Some("main".to_string())),
                        origin_url: Some(Some("https://github.com/openai/codex".to_string())),
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed git metadata");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        sha: Some(None),
                        branch: Some(None),
                        origin_url: Some(None),
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("clear git metadata");

        assert!(thread.git_info.is_none());
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["git"], json!({}));

        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ None,
            /*new_thread_memory_mode*/ None,
        )
        .await;
        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread after reconcile");
        assert!(thread.git_info.is_none());

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set memory mode after git clear");
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"].get("git"), None);
        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ None,
            /*new_thread_memory_mode*/ None,
        )
        .await;
        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread after memory mode update with no git");
        assert!(thread.git_info.is_none());

        assert_eq!(
            runtime
                .delete_thread(thread_id)
                .await
                .expect("delete sqlite thread row"),
            1
        );
        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    git_info: Some(GitInfoPatch {
                        branch: Some(Some("feature".to_string())),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("partially update after clear with missing sqlite row");
        let git_info = thread.git_info.expect("branch should be present");
        assert_eq!(git_info.commit_hash, None);
        assert_eq!(git_info.branch.as_deref(), Some("feature"));
        assert_eq!(git_info.repository_url, None);

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set memory mode after git clear and partial update");
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"].get("git"), None);
        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ None,
            /*new_thread_memory_mode*/ None,
        )
        .await;
        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread after memory mode update");
        let git_info = thread.git_info.expect("branch should remain present");
        assert_eq!(git_info.commit_hash, None);
        assert_eq!(git_info.branch.as_deref(), Some("feature"));
        assert_eq!(git_info.repository_url, None);
    }

    #[tokio::test]
    async fn update_thread_metadata_rejects_mismatched_session_meta_id() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let filename_uuid = Uuid::from_u128(303);
        let metadata_uuid = Uuid::from_u128(304);
        let thread_id = ThreadId::from_string(&filename_uuid.to_string()).expect("valid thread id");
        let path = write_session_file(home.path(), "2025-01-03T15-00-00", filename_uuid)
            .expect("session file");
        let content = std::fs::read_to_string(&path).expect("read rollout");
        std::fs::write(
            &path,
            content.replace(&filename_uuid.to_string(), &metadata_uuid.to_string()),
        )
        .expect("rewrite rollout");

        let err = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    memory_mode: Some(ThreadMemoryMode::Enabled),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect_err("mismatch should fail");

        assert!(matches!(err, ThreadStoreError::Internal { .. }));
        assert!(err.to_string().contains("metadata id mismatch"));
    }

    #[tokio::test]
    async fn update_thread_metadata_applies_combined_explicit_patch() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(305);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T15-30-00", uuid).expect("session file");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("Combined metadata".to_string())),
                    memory_mode: Some(ThreadMemoryMode::Disabled),
                    git_info: Some(GitInfoPatch {
                        branch: Some(Some("combined".to_string())),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("combined patch should apply");

        assert_eq!(thread.name.as_deref(), Some("Combined metadata"));
        assert_eq!(
            thread.git_info.expect("git info").branch.as_deref(),
            Some("combined")
        );
        let appended = last_rollout_item(path.as_path());
        assert_eq!(appended["type"], "session_meta");
        assert_eq!(appended["payload"]["memory_mode"], "disabled");
        assert_eq!(appended["payload"]["git"]["branch"], "combined");
        let memory_mode = runtime
            .get_thread_memory_mode(thread_id)
            .await
            .expect("thread memory mode should be readable");
        assert_eq!(memory_mode.as_deref(), Some("disabled"));
    }

    #[tokio::test]
    async fn default_run_config_patch_wins_over_explicit_model_columns() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_056);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-40-00", uuid).expect("session file");

        let run_config = protocol::protocol::ThreadRunConfig {
            model: "run-config-model".to_string(),
            model_provider: "run-config-provider".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
            service_tier: None,
        };
        // No explicit mode: the documented default is that the atomic run
        // config derives and therefore wins over the explicit model columns.
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    run_config: Some(run_config.clone()),
                    model: Some("explicit-model".to_string()),
                    model_provider: Some("explicit-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::HIGH),
                    model_columns_authoritative: true,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("default run config patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.run_config, Some(run_config.clone()));
        assert_eq!(metadata.model.as_deref(), Some("run-config-model"));
        assert_eq!(metadata.model_provider, "run-config-provider");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::LOW)
        );
    }

    #[tokio::test]
    async fn run_config_patch_atomically_repairs_model_provider_and_effort() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_051);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-35-00", uuid).expect("session file");
        let run_config = protocol::protocol::ThreadRunConfig {
            model: "deepseek-flash".to_string(),
            model_provider: "deepseek".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
            service_tier: None,
        };

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("wrong-model".to_string()),
                    model_provider: Some("openai".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::HIGH),
                    run_config: Some(run_config.clone()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("atomic run config patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.model.as_deref(), Some("deepseek-flash"));
        assert_eq!(metadata.model_provider, "deepseek");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::LOW)
        );
        assert_eq!(metadata.run_config, Some(run_config));
    }

    #[tokio::test]
    async fn run_config_column_only_patch_leaves_model_columns_untouched() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_052);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-36-00", uuid).expect("session file");

        // The stored projection already reflects the newest model fact.
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("live-model".to_string()),
                    model_provider: Some("live-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed projection");

        let run_config = protocol::protocol::ThreadRunConfig {
            model: "live-model".to_string(),
            model_provider: "live-provider".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
            service_tier: Some("priority".to_string()),
        };
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    run_config: Some(run_config.clone()),
                    run_config_patch_mode: crate::RunConfigPatchMode::RunConfigColumnOnly,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("column-only run config patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.run_config, Some(run_config));
        assert_eq!(metadata.model.as_deref(), Some("live-model"));
        assert_eq!(metadata.model_provider, "live-provider");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::LOW)
        );
    }

    #[tokio::test]
    async fn run_config_column_only_patch_prefers_explicit_model_fields() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_053);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-37-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("live-model".to_string()),
                    model_provider: Some("live-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed projection");

        let run_config = protocol::protocol::ThreadRunConfig {
            model: "older-model".to_string(),
            model_provider: "older-provider".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::HIGH),
            service_tier: None,
        };
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("newest-model".to_string()),
                    model_provider: Some("newest-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::MEDIUM),
                    run_config: Some(run_config.clone()),
                    run_config_patch_mode: crate::RunConfigPatchMode::RunConfigColumnOnly,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("column-only run config patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.run_config, Some(run_config));
        assert_eq!(
            metadata.model.as_deref(),
            Some("newest-model"),
            "column-only mode must not derive the model column from the run config"
        );
        assert_eq!(metadata.model_provider, "newest-provider");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::MEDIUM)
        );
    }

    #[tokio::test]
    async fn name_or_preview_patch_does_not_touch_model_columns() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_054);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-38-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("live-model".to_string()),
                    model_provider: Some("live-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed projection");

        // A name patch also re-reconciles the rollout (a pre-existing path), so
        // assert the patch-application semantics directly here: the name write
        // itself must not derive the model columns.
        let state_db = store
            .state_db()
            .await
            .expect("state db should be configured");
        write_metadata_update(
            &store,
            &state_db,
            thread_id,
            ThreadMetadataPatch {
                name: Some(Some("Renamed thread".to_string())),
                ..Default::default()
            },
            /*include_archived*/ false,
            /*live_rollout_path*/ None,
        )
        .await
        .expect("name patch should apply");
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    preview: Some("Updated preview".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("preview patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.title, "Renamed thread");
        assert_eq!(metadata.preview.as_deref(), Some("Updated preview"));
        assert_eq!(metadata.model.as_deref(), Some("live-model"));
        assert_eq!(metadata.model_provider, "live-provider");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::LOW)
        );
    }

    #[tokio::test]
    async fn column_only_authoritative_patch_clears_reasoning_effort() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_055);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-39-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("live-model".to_string()),
                    model_provider: Some("live-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed projection");

        // A bare `None` means "unchanged"; the authoritative flag is what lets
        // this patch actually clear the column.
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    run_config: Some(protocol::protocol::ThreadRunConfig {
                        model: "live-model".to_string(),
                        model_provider: "live-provider".to_string(),
                        reasoning_effort: None,
                        service_tier: None,
                    }),
                    run_config_patch_mode: crate::RunConfigPatchMode::RunConfigColumnOnly,
                    model_columns_authoritative: true,
                    model: Some("live-model".to_string()),
                    model_provider: Some("live-provider".to_string()),
                    reasoning_effort: None,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("authoritative column-only patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(
            metadata.reasoning_effort, None,
            "the authoritative flag must let a column-only patch clear the effort"
        );
        assert_eq!(metadata.model.as_deref(), Some("live-model"));
        assert_eq!(metadata.model_provider, "live-provider");
    }

    #[tokio::test]
    async fn repaired_run_config_survives_a_later_rollout_reconcile() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_058);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path =
            write_session_file(home.path(), "2025-01-03T15-42-00", uuid).expect("session file");

        // The rollout records an older run config, then a newer turn fact.
        let stale_run_config = protocol::protocol::ThreadRunConfig {
            model: "stale-model".to_string(),
            model_provider: "stale-provider".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
            service_tier: None,
        };
        {
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .append(true)
                .open(&path)
                .expect("open rollout");
            writeln!(
                file,
                "{}",
                serde_json::json!({
                    "timestamp": "2025-01-03T15:42:01Z",
                    "type": "event_msg",
                    "payload": {"type": "thread_run_config_updated", "runConfig": stale_run_config}
                })
            )
            .expect("append run config");
            writeln!(
                file,
                "{}",
                serde_json::json!({
                    "timestamp": "2025-01-03T15:42:02Z",
                    "type": "turn_context",
                    "payload": {
                        "cwd": home.path(),
                        "approval_policy": "never",
                        "sandbox_policy": {"type": "danger-full-access"},
                        "model": "live-model",
                        "effort": "low",
                        "summary": "auto"
                    }
                })
            )
            .expect("append turn context");
        }

        // A reconciled row: model columns follow the newest fact, run config
        // already restated from them.
        let repaired_run_config = protocol::protocol::ThreadRunConfig {
            model: "live-model".to_string(),
            model_provider: "test-provider".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
            service_tier: None,
        };
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model: Some("live-model".to_string()),
                    model_provider: Some("test-provider".to_string()),
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    run_config: Some(repaired_run_config.clone()),
                    run_config_patch_mode: crate::RunConfigPatchMode::RunConfigColumnOnly,
                    model_columns_authoritative: true,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed repaired row");

        // A rename re-extracts the whole rollout. Its older run config must not
        // overwrite the repaired column.
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("Renamed after repair".to_string())),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("rename should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(metadata.title, "Renamed after repair");
        assert_eq!(
            metadata.run_config,
            Some(repaired_run_config),
            "a rollout re-extraction must not roll back the repaired run config"
        );
        assert_eq!(metadata.model.as_deref(), Some("live-model"));
        assert_eq!(
            metadata.model_provider, "test-provider",
            "the provider must stay consistent with the repaired run config"
        );
    }

    #[tokio::test]
    async fn authoritative_flag_without_a_run_config_keeps_effort() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3_057);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-41-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    reasoning_effort: Some(protocol::openai_models::ReasoningEffort::LOW),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("seed effort");

        // The flag is documented as column-only-only; a patch without a run
        // config must not use it to clear the effort.
        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    model_columns_authoritative: true,
                    model: Some("live-model".to_string()),
                    reasoning_effort: None,
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("non-run-config patch should apply");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("state read should succeed")
            .expect("thread metadata should exist");
        assert_eq!(
            metadata.reasoning_effort,
            Some(protocol::openai_models::ReasoningEffort::LOW),
            "the authoritative flag must be inert without a run config"
        );
        assert_eq!(metadata.model.as_deref(), Some("live-model"));
    }

    #[tokio::test]
    async fn metadata_patch_preserves_existing_name_over_derived_title() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));
        let uuid = Uuid::from_u128(306);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-45-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("User chosen name".to_string())),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set explicit name");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    title: Some("Derived first message".to_string()),
                    preview: Some("Derived first message".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("apply observed metadata");

        assert_eq!(thread.name.as_deref(), Some("User chosen name"));
        let same_title_outcome = store
            .set_thread_title_if_absent(
                thread_id,
                "User chosen name".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("same derived title should be a no-op");
        assert_eq!(
            same_title_outcome.outcome,
            ThreadTitleUpdateOutcome::AlreadyNamed,
            "matching text is not proof that the derived title CAS applied"
        );
    }

    #[tokio::test]
    async fn concurrent_derived_titles_persist_exactly_one_stable_name() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));
        let uuid = Uuid::from_u128(3307);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-46-00", uuid).expect("session file");

        let first = store.update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                title: Some("First accepted message".to_string()),
                ..Default::default()
            },
            include_archived: false,
        });
        let second = store.update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                title: Some("Competing accepted message".to_string()),
                ..Default::default()
            },
            include_archived: false,
        });
        let (first_result, second_result) = tokio::join!(first, second);
        first_result.expect("first title update");
        second_result.expect("second title update");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");
        let persisted = thread.name.expect("one persisted title");
        assert!(persisted == "First accepted message" || persisted == "Competing accepted message");
    }

    #[tokio::test]
    async fn durable_title_winner_survives_reconciliation() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(3310);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_chat_session_file(home.path(), "2025-01-03T15-49-00", uuid)
            .expect("Chat session file");

        store
            .set_thread_title_if_absent(
                thread_id,
                "Hello from user".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("first title should persist in SQLite");
        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("read SQLite thread")
            .expect("SQLite title should persist");
        assert_eq!(persisted.title, "Hello from user");
        assert!(
            !home.path().join("session_index.jsonl").exists(),
            "no session index sidecar should be written"
        );

        let competing = store
            .set_thread_title_if_absent(
                thread_id,
                "Competing accepted message".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("competing title should observe the durable winner");
        assert_eq!(competing.outcome, ThreadTitleUpdateOutcome::AlreadyNamed);
        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("read SQLite thread after competition")
                .expect("SQLite title should remain")
                .title,
            "Hello from user"
        );

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    title: Some("Hello from user".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("durable metadata reconciliation should be a no-op");
        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("read SQLite thread after reconciliation")
                .expect("SQLite title should remain")
                .title,
            "Hello from user"
        );

        let repeated = store
            .set_thread_title_if_absent(
                thread_id,
                "Hello from user".to_string(),
                /*include_archived*/ false,
            )
            .await
            .expect("later retry should be a no-op");
        assert_eq!(repeated.outcome, ThreadTitleUpdateOutcome::AlreadyNamed);
    }

    #[tokio::test]
    async fn concurrent_explicit_name_wins_over_derived_title_in_both_stores() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime));
        let uuid = Uuid::from_u128(3308);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T15-47-00", uuid).expect("session file");

        let derived = store.update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                title: Some("Derived first message".to_string()),
                ..Default::default()
            },
            include_archived: false,
        });
        let explicit = store.update_thread_metadata(UpdateThreadMetadataParams {
            thread_id,
            patch: ThreadMetadataPatch {
                name: Some(Some("User chosen name".to_string())),
                ..Default::default()
            },
            include_archived: false,
        });
        let (derived_result, explicit_result) = tokio::join!(derived, explicit);
        derived_result.expect("derived title update");
        explicit_result.expect("explicit name update");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");
        assert_eq!(thread.name.as_deref(), Some("User chosen name"));
    }

    #[tokio::test]
    async fn metadata_patch_preserves_agent_fields_unless_explicitly_patched() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(307);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T16-00-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    agent_nickname: Some(Some("owner".to_string())),
                    agent_role: Some(Some("project-pm".to_string())),
                    agent_path: Some(Some("/self".to_string())),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set agent metadata");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    title: Some("Observed title".to_string()),
                    updated_at: Some(Utc::now()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("apply ordinary metadata refresh");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("read sqlite metadata")
            .expect("sqlite metadata");
        assert_eq!(metadata.agent_nickname.as_deref(), Some("owner"));
        assert_eq!(metadata.agent_role.as_deref(), Some("project-pm"));

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    agent_role: Some(Some("feature-owner".to_string())),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("update agent role");
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("read sqlite metadata")
            .expect("sqlite metadata");
        assert_eq!(metadata.agent_role.as_deref(), Some("feature-owner"));

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    agent_role: Some(None),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("clear agent role");
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("read sqlite metadata")
            .expect("sqlite metadata");
        assert_eq!(metadata.agent_role, None);
        assert_eq!(metadata.agent_nickname.as_deref(), Some("owner"));
    }

    #[tokio::test]
    async fn metadata_patch_applies_latest_preview_and_first_user_message() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(313);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T19-00-00", uuid).expect("session file");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    preview: Some("Original preview".to_string()),
                    first_user_message: Some("Original first message".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("set observed metadata");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    preview: Some("Later preview".to_string()),
                    first_user_message: Some("Later first message".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("apply later observed metadata");

        assert_eq!(thread.preview, "Hello from user");
        assert_eq!(
            thread.first_user_message.as_deref(),
            Some("Hello from user")
        );
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read")
            .expect("sqlite metadata");
        assert_eq!(metadata.preview.as_deref(), Some("Later preview"));
        assert_eq!(
            metadata.first_user_message.as_deref(),
            Some("Later first message")
        );
    }

    #[tokio::test]
    async fn observed_metadata_rejects_unknown_thread_without_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(314);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");

        let err = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    preview: Some("phantom".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect_err("metadata-only update should not create a missing thread");

        assert!(matches!(
            err,
            ThreadStoreError::InvalidRequest { message }
                if message == format!("thread not found: {thread_id}")
        ));
        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("sqlite metadata read");
        assert!(metadata.is_none());
    }

    #[tokio::test]
    async fn update_thread_metadata_recreates_missing_archived_sqlite_row_as_archived() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(315);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_archived_session_file(home.path(), "2025-01-03T19-30-00", uuid)
            .expect("archived session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    preview: Some("Archived missing sqlite row".to_string()),
                    ..Default::default()
                },
                include_archived: true,
            })
            .await
            .expect("update archived thread without sqlite row");

        assert!(thread.archived_at.is_some());
        assert!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("get metadata")
                .expect("metadata")
                .archived_at
                .is_some()
        );
    }

    #[tokio::test]
    async fn observed_metadata_normalizes_cwd_for_list_filters() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        let uuid = Uuid::from_u128(316);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T20-00-00", uuid).expect("session file");
        let workspace = home.path().join("workspace");
        let child = workspace.join("child");
        std::fs::create_dir_all(child.as_path()).expect("create workspace");
        let unnormalized_cwd = child.join("..");
        let normalized_cwd = utils_absolute_path::normalize_for_path_comparison(workspace.as_path())
            .expect("normalize cwd");

        store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    cwd: Some(unnormalized_cwd),
                    preview: Some("cwd preview".to_string()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("update observed cwd");

        let metadata = runtime
            .get_thread(thread_id)
            .await
            .expect("get metadata")
            .expect("metadata");
        assert_eq!(metadata.cwd, normalized_cwd);
        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::UpdatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: Some(Vec::new()),
                cwd_filters: Some(vec![workspace]),
                archived: false,
                search_term: None,
                use_state_db_only: true,
            })
            .await
            .expect("list threads by cwd");
        assert_eq!(
            page.items
                .iter()
                .map(|thread| thread.thread_id)
                .collect::<Vec<_>>(),
            vec![thread_id]
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_keeps_archived_thread_archived_in_sqlite() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(307);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T16-00-00", uuid)
            .expect("archived session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            archived_path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ Some(true),
            /*new_thread_memory_mode*/ None,
        )
        .await;
        assert!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("get metadata")
                .expect("metadata")
                .archived_at
                .is_some()
        );

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("Archived title".to_string())),
                    ..Default::default()
                },
                include_archived: true,
            })
            .await
            .expect("set archived thread name");

        assert!(thread.archived_at.is_some());
        assert!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("get metadata")
                .expect("metadata")
                .archived_at
                .is_some()
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_keeps_live_archived_thread_archived_in_sqlite() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(308);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T16-30-00", uuid)
            .expect("archived session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        rollout::state_db::reconcile_rollout(
            Some(runtime.as_ref()),
            archived_path.as_path(),
            config.default_model_provider_id.as_str(),
            /*builder*/ None,
            &[],
            /*archived_only*/ Some(true),
            /*new_thread_memory_mode*/ None,
        )
        .await;
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(archived_path.clone()),
                history: None,
                include_archived: true,
                metadata: test_thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume archived live thread");

        let thread = store
            .update_thread_metadata(UpdateThreadMetadataParams {
                thread_id,
                patch: ThreadMetadataPatch {
                    name: Some(Some("Live archived title".to_string())),
                    ..Default::default()
                },
                include_archived: true,
            })
            .await
            .expect("set archived thread name");

        assert!(thread.archived_at.is_some());
        assert!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("get metadata")
                .expect("metadata")
                .archived_at
                .is_some()
        );
    }

    fn test_thread_metadata() -> ThreadPersistenceMetadata {
        ThreadPersistenceMetadata {
            cwd: Some(std::env::current_dir().expect("cwd")),
            model_provider: "test-provider".to_string(),
            memory_mode: ThreadMemoryMode::Enabled,
            root_agent_role: None,
            root_agent_role_description: None,
            root_agent_role_instructions: None,
            root_agent_path: None,
            root_thread_mode: None,
        }
    }

    fn last_rollout_item(path: &std::path::Path) -> Value {
        let last_line = std::fs::read_to_string(path)
            .expect("read rollout")
            .lines()
            .last()
            .expect("last line")
            .to_string();
        serde_json::from_str(&last_line).expect("json line")
    }

    fn last_session_meta_item_with_subscriptions(path: &std::path::Path) -> Value {
        std::fs::read_to_string(path)
            .expect("read rollout")
            .lines()
            .rev()
            .map(|line| serde_json::from_str::<Value>(line).expect("json line"))
            .find(|item| {
                item["type"] == "session_meta" && !item["payload"]["subscriptions"].is_null()
            })
            .expect("session meta item with subscriptions")
    }
}
