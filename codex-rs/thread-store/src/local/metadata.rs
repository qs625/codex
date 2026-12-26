use std::sync::Once;

use protocol::ThreadId;
use protocol::protocol::AskForApproval;
use protocol::protocol::SandboxPolicy;
use rollout::read_session_meta_line;
use state::ThreadMetadata;

use super::LocalThreadStore;
use super::helpers::distinct_thread_metadata_title;
use super::helpers::git_info_from_parts;
use super::helpers::set_thread_name_from_title;
use crate::StoredThread;

pub(super) struct ThreadMetadataOverlay {
    title: Option<String>,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
    agent_role_description: Option<String>,
    agent_role_instructions: Option<String>,
    applied_base_instructions: Option<String>,
    root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    system_thread: Option<protocol::protocol::SystemThreadKind>,
    token_usage: Option<protocol::protocol::TokenUsage>,
}

impl ThreadMetadataOverlay {
    pub(super) fn from_metadata(metadata: &ThreadMetadata) -> Self {
        Self {
            title: distinct_thread_metadata_title(metadata),
            agent_nickname: metadata.agent_nickname.clone(),
            agent_role: metadata.agent_role.clone(),
            agent_role_description: metadata.agent_role_description.clone(),
            agent_role_instructions: metadata.agent_role_instructions.clone(),
            applied_base_instructions: metadata.applied_base_instructions.clone(),
            root_thread_mode: metadata.root_thread_mode,
            system_thread: metadata.system_thread,
            token_usage: token_usage_from_tokens_used(metadata.tokens_used),
        }
    }

    pub(super) fn apply_to_thread(self, thread: &mut StoredThread) {
        if let Some(title) = self.title {
            set_thread_name_from_title(thread, title);
        }
        if thread.agent_nickname.is_none() {
            thread.agent_nickname = self.agent_nickname;
        }
        if thread.agent_role.is_none() {
            thread.agent_role = self.agent_role;
        }
        if thread.agent_role_description.is_none() {
            thread.agent_role_description = self.agent_role_description;
        }
        if thread.agent_role_instructions.is_none() {
            thread.agent_role_instructions = self.agent_role_instructions;
        }
        if thread.applied_base_instructions.is_none() {
            thread.applied_base_instructions = self.applied_base_instructions;
        }
        if thread.root_thread_mode.is_none() {
            thread.root_thread_mode = self.root_thread_mode;
        }
        if thread.system_thread.is_none() {
            thread.system_thread = self.system_thread;
        }
        if thread.token_usage.is_none() {
            thread.token_usage = self.token_usage;
        }
    }
}

pub(super) async fn read_sqlite_metadata(
    store: &LocalThreadStore,
    thread_id: ThreadId,
) -> Option<ThreadMetadata> {
    let runtime = store.state_db().await?;
    match runtime.get_thread(thread_id).await {
        Ok(metadata) => metadata,
        Err(err) => {
            tracing::warn!(
                thread_id = %thread_id,
                "state db get_thread failed during metadata read; falling back to rollout: {err}"
            );
            None
        }
    }
}

pub(super) async fn stored_thread_from_sqlite_metadata(
    store: &LocalThreadStore,
    metadata: ThreadMetadata,
) -> StoredThread {
    // Counts the head scan this function performs. The counter lives here, not
    // at a call site, because the scan is this function's own work: every
    // caller that reaches it pays that scan, and the metadata-only read avoids
    // it only by passing a `forked_from_id` it already has. Counting the scan
    // at its source is what lets a test fail when the redundant scan returns.
    #[cfg(test)]
    store
        .session_meta_line_scans
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let forked_from_id = match read_session_meta_line(metadata.rollout_path.as_path()).await {
        Ok(meta_line) => meta_line.meta.forked_from_id,
        Err(err) => {
            tracing::warn!(
                thread_id = %metadata.id,
                path = %metadata.rollout_path.display(),
                "failed to read session meta line for forked_from_id: {err}"
            );
            None
        }
    };
    stored_thread_from_sqlite_metadata_with_forked_from_id(store, metadata, forked_from_id).await
}

pub(super) async fn stored_thread_from_sqlite_metadata_with_forked_from_id(
    store: &LocalThreadStore,
    metadata: ThreadMetadata,
    forked_from_id: Option<ThreadId>,
) -> StoredThread {
    // Titles live only in SQLite (`threads.title`); there is no JSONL fallback.
    let name = distinct_thread_metadata_title(&metadata);
    let preview = metadata
        .preview
        .clone()
        .or_else(|| metadata.first_user_message.clone())
        .unwrap_or_default();
    let skills = rollout::state_db::get_thread_skills(
        store.state_db().await.as_deref(),
        metadata.id,
        "thread_store.read_thread",
    )
    .await
    .unwrap_or_default();
    // `get_thread_skills` logs its own DB failures via `rollout::state_db`;
    // `None` here means "no skills", either absent or already warned.
    StoredThread {
        thread_id: metadata.id,
        rollout_path: Some(metadata.rollout_path),
        forked_from_id,
        preview,
        name,
        model_provider: if metadata.model_provider.is_empty() {
            store.config.default_model_provider_id.clone()
        } else {
            metadata.model_provider
        },
        model: metadata.model,
        reasoning_effort: metadata.reasoning_effort,
        created_at: metadata.created_at,
        updated_at: metadata.updated_at,
        archived_at: metadata.archived_at,
        cwd: metadata.cwd,
        cli_version: metadata.cli_version,
        source: thread_store_api::parse_session_source(&metadata.source),
        thread_source: metadata.thread_source,
        root_thread_mode: metadata.root_thread_mode,
        system_thread: metadata.system_thread,
        agent_nickname: metadata.agent_nickname,
        agent_role: metadata.agent_role,
        agent_role_description: metadata.agent_role_description,
        agent_role_instructions: metadata.agent_role_instructions,
        applied_base_instructions: metadata.applied_base_instructions,
        agent_path: None,
        git_info: git_info_from_parts(
            metadata.git_sha,
            metadata.git_branch,
            metadata.git_origin_url,
        ),
        approval_mode: parse_or_default(&metadata.approval_mode, AskForApproval::OnRequest),
        sandbox_policy: parse_or_default(
            &metadata.sandbox_policy,
            SandboxPolicy::new_read_only_policy(),
        ),
        token_usage: token_usage_from_tokens_used(metadata.tokens_used),
        first_user_message: metadata.first_user_message,
        thread_status: metadata.thread_status,
        skills,
        history: None,
    }
}

pub(super) fn apply_sqlite_metadata_overlay_to_rollout_thread(
    thread: &mut StoredThread,
    metadata: ThreadMetadata,
) {
    // Titles live only in SQLite; overlay the durable title onto the
    // rollout-backed read.
    if let Some(title) = distinct_thread_metadata_title(&metadata) {
        set_thread_name_from_title(thread, title);
    }
    if thread.agent_nickname.is_none() {
        thread.agent_nickname = metadata.agent_nickname;
    }
    if thread.agent_role.is_none() {
        thread.agent_role = metadata.agent_role;
    }
    if thread.agent_role_description.is_none() {
        thread.agent_role_description = metadata.agent_role_description;
    }
    if thread.agent_role_instructions.is_none() {
        thread.agent_role_instructions = metadata.agent_role_instructions;
    }
    if thread.applied_base_instructions.is_none() {
        thread.applied_base_instructions = metadata.applied_base_instructions;
    }
    if thread.root_thread_mode.is_none() {
        thread.root_thread_mode = metadata.root_thread_mode;
    }
    if thread.system_thread.is_none() {
        thread.system_thread = metadata.system_thread;
    }
    if thread.token_usage.is_none() {
        thread.token_usage = token_usage_from_tokens_used(metadata.tokens_used);
    }

    let existing_git_info = thread.git_info.take();
    let (fallback_sha, fallback_branch, fallback_origin_url) = match existing_git_info {
        Some(info) => (
            info.commit_hash.map(|sha| sha.0),
            info.branch,
            info.repository_url,
        ),
        None => (None, None, None),
    };
    thread.git_info = git_info_from_parts(
        metadata.git_sha.or(fallback_sha),
        metadata.git_branch.or(fallback_branch),
        metadata.git_origin_url.or(fallback_origin_url),
    );
}

/// Rebuild the `token_usage` projection from the persisted `tokens_used`
/// column. SQLite only stores the total, so the breakdown fields are left at
/// zero; `None` means no usage has been recorded yet.
pub(super) fn token_usage_from_tokens_used(tokens_used: i64) -> Option<protocol::protocol::TokenUsage> {
    (tokens_used > 0).then(|| protocol::protocol::TokenUsage {
        total_tokens: tokens_used,
        ..Default::default()
    })
}

pub(super) fn prefer_rollout_summary_with_sqlite_metadata(
    mut sqlite_thread: StoredThread,
    mut rollout_thread: StoredThread,
) -> StoredThread {
    if sqlite_thread.name.is_some() {
        rollout_thread.name = sqlite_thread.name.take();
    }
    rollout_thread.git_info = sqlite_thread.git_info;
    rollout_thread.thread_status = sqlite_thread.thread_status;
    if rollout_thread.system_thread.is_none() {
        rollout_thread.system_thread = sqlite_thread.system_thread;
    }
    if rollout_thread.agent_role_description.is_none() {
        rollout_thread.agent_role_description = sqlite_thread.agent_role_description;
    }
    if rollout_thread.agent_role_instructions.is_none() {
        rollout_thread.agent_role_instructions = sqlite_thread.agent_role_instructions;
    }
    // SQLite is the durable current-state index for the applied base, so it
    // wins over the rollout summary even when the rollout carries one.
    rollout_thread.applied_base_instructions = sqlite_thread.applied_base_instructions;
    if rollout_thread.skills.is_empty() {
        rollout_thread.skills = sqlite_thread.skills;
    }
    if rollout_thread.token_usage.is_none() {
        rollout_thread.token_usage = sqlite_thread.token_usage;
    }
    rollout_thread
}

fn parse_or_default<T>(value: &str, default: T) -> T
where
    T: serde::de::DeserializeOwned,
{
    match serde_json::from_str(value)
        .or_else(|_| serde_json::from_value(serde_json::Value::String(value.to_string())))
    {
        Ok(parsed) => parsed,
        Err(err) => {
            static WARN_ONCE: Once = Once::new();
            WARN_ONCE.call_once(|| {
                tracing::warn!(
                    "failed to parse thread metadata field, falling back to default: {err}"
                );
            });
            default
        }
    }
}
