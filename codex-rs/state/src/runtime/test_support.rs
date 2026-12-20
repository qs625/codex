#[cfg(test)]
use chrono::DateTime;
#[cfg(test)]
use chrono::Utc;
#[cfg(test)]
use protocol::ThreadId;
#[cfg(test)]
use protocol::openai_models::ReasoningEffort;
#[cfg(test)]
use protocol::protocol::AskForApproval;
#[cfg(test)]
use protocol::protocol::SandboxPolicy;
#[cfg(test)]
use std::path::Path;
#[cfg(test)]
use std::path::PathBuf;
#[cfg(test)]
use std::time::SystemTime;
#[cfg(test)]
use std::time::UNIX_EPOCH;
#[cfg(test)]
use uuid::Uuid;

#[cfg(test)]
use crate::ThreadMetadata;
#[cfg(test)]
use sqlx::SqlitePool;
#[cfg(test)]
use sqlx::sqlite::SqliteConnectOptions;

#[cfg(test)]
pub(super) fn unique_temp_dir() -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_nanos());
    std::env::temp_dir().join(format!(
        "codex-state-runtime-test-{nanos}-{}",
        Uuid::new_v4()
    ))
}

#[cfg(test)]
pub(super) async fn open_db_pool(path: &Path) -> SqlitePool {
    SqlitePool::connect_with(
        SqliteConnectOptions::new()
            .filename(path)
            .create_if_missing(false),
    )
    .await
    .expect("open sqlite pool")
}

#[cfg(test)]
pub(super) fn test_thread_metadata(
    codex_home: &Path,
    thread_id: ThreadId,
    cwd: PathBuf,
) -> ThreadMetadata {
    let now = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).expect("timestamp");
    ThreadMetadata {
        id: thread_id,
        rollout_path: codex_home.join(format!("rollout-{thread_id}.jsonl")),
        created_at: now,
        updated_at: now,
        source: "cli".to_string(),
        thread_source: None,
        root_thread_mode: None,
        system_thread: None,
        agent_nickname: None,
        agent_role: None,
        agent_role_description: None,
        agent_role_instructions: None,
        applied_base_instructions: None,
        model_provider: "test-provider".to_string(),
        model: Some("gpt-5".to_string()),
        reasoning_effort: Some(ReasoningEffort::MEDIUM),
        run_config: None,
        cwd,
        cli_version: "0.0.0".to_string(),
        title: String::new(),
        title_initialized: false,
        preview: Some("hello".to_string()),
        sandbox_policy: crate::extract::enum_to_string(&SandboxPolicy::new_read_only_policy()),
        approval_mode: crate::extract::enum_to_string(&AskForApproval::OnRequest),
        tokens_used: 0,
        first_user_message: Some("hello".to_string()),
        archived_at: None,
        git_sha: None,
        git_branch: None,
        git_origin_url: None,
        subscriptions: None,
        thread_status: None,
    }
}
