#![allow(warnings, clippy::all)]

use super::*;
use crate::list::parse_cursor;
use chrono::DateTime;
use chrono::NaiveDateTime;
use chrono::Timelike;
use chrono::Utc;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use tempfile::TempDir;

#[test]
fn cursor_to_anchor_normalizes_timestamp_format() {
    let ts_str = "2026-01-27T12-34-56";
    let cursor = parse_cursor(ts_str).expect("cursor should parse");
    let anchor = cursor_to_anchor(Some(&cursor)).expect("anchor should parse");

    let naive =
        NaiveDateTime::parse_from_str(ts_str, "%Y-%m-%dT%H-%M-%S").expect("ts should parse");
    let expected_ts = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc)
        .with_nanosecond(0)
        .expect("nanosecond");

    assert_eq!(anchor.ts, expected_ts);
    assert_eq!(anchor.id, None);
}

#[test]
fn cursor_to_anchor_preserves_thread_id_tie_breaker() {
    let thread_id = "00000000-0000-0000-0000-000000000201";
    let cursor = parse_cursor(&format!("2026-01-27T12-34-56|{thread_id}"))
        .expect("cursor should parse");
    let anchor = cursor_to_anchor(Some(&cursor)).expect("anchor should parse");

    assert_eq!(
        anchor.id,
        Some(ThreadId::from_string(thread_id).expect("valid thread id"))
    );
}

#[tokio::test]
async fn try_init_waits_for_concurrent_startup_backfill() -> anyhow::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string()).await?;
    let claimed = runtime.try_claim_backfill(/*lease_seconds*/ 60).await?;
    assert!(claimed);
    let runtime_for_completion = runtime.clone();
    let complete_backfill = tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
        runtime_for_completion
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
    });

    let initialized = try_init_with_roots_and_backfill_lease(
        home.path().to_path_buf(),
        home.path().to_path_buf(),
        "test-provider".to_string(),
        /*backfill_lease_seconds*/ 60,
    )
    .await?;
    complete_backfill.await??;
    assert_eq!(
        initialized.get_backfill_state().await?.status,
        state::BackfillStatus::Complete
    );

    Ok(())
}

#[tokio::test]
async fn try_init_times_out_waiting_for_stuck_startup_backfill() -> anyhow::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string()).await?;
    let claimed = runtime.try_claim_backfill(/*lease_seconds*/ 60).await?;
    assert!(claimed);

    let result = try_init_with_roots_and_backfill_lease(
        home.path().to_path_buf(),
        home.path().to_path_buf(),
        "test-provider".to_string(),
        /*backfill_lease_seconds*/ 60,
    )
    .await;
    let err = match result {
        Ok(_) => panic!("state db init should not wait forever for incomplete backfill"),
        Err(err) => err,
    };
    assert!(
        err.to_string()
            .contains("timed out waiting for state db backfill"),
        "unexpected error: {err}"
    );

    Ok(())
}

#[tokio::test]
async fn try_init_settles_archived_active_thread_without_rollout() -> anyhow::Result<()> {
    let home = TempDir::new().expect("temp dir");
    let runtime =
        state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string()).await?;
    runtime.mark_backfill_complete(/*last_watermark*/ None).await?;
    let thread_id = ThreadId::new();
    let mut metadata = state::ThreadMetadataBuilder::new(
        thread_id,
        home.path().join(format!("archived_sessions/rollout-{thread_id}.jsonl")),
        Utc::now(),
        protocol::protocol::SessionSource::Cli,
    )
    .build("test-provider");
    metadata.archived_at = Some(Utc::now());
    runtime.upsert_thread(&metadata).await?;
    runtime
        .set_thread_status(
            thread_id,
            Some(&protocol::protocol::ThreadLifecycleStatus::Active {
                active_flags: vec![protocol::protocol::ThreadLifecycleActiveFlag::Running],
            }),
        )
        .await?;
    drop(runtime);

    let initialized = try_init_with_roots_and_backfill_lease(
        home.path().to_path_buf(),
        home.path().to_path_buf(),
        "test-provider".to_string(),
        /*backfill_lease_seconds*/ 60,
    )
    .await?;

    assert_eq!(
        initialized
            .get_thread(thread_id)
            .await?
            .expect("thread should exist")
            .thread_status,
        Some(protocol::protocol::ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
        }),
    );

    Ok(())
}

fn write_reconcile_rollout(
    codex_home: &Path,
    uuid: uuid::Uuid,
    git: Option<protocol::protocol::GitInfo>,
    memory_mode: Option<&str>,
    dynamic_tools: Option<Vec<DynamicToolSpec>>,
) -> PathBuf {
    let sessions = codex_home.join("sessions");
    std::fs::create_dir_all(sessions.as_path()).expect("create sessions dir");
    let path = sessions.join(format!("rollout-2026-01-27T12-34-56-{uuid}.jsonl"));
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let meta = protocol::protocol::SessionMeta {
        id: thread_id,
        forked_from_id: None,
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        cwd: codex_home.to_path_buf(),
        originator: "cli".to_string(),
        cli_version: "0.0.0".to_string(),
        source: protocol::protocol::SessionSource::Cli,
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        model_provider: Some("test-provider".to_string()),
        base_instructions: None,
        dynamic_tools,
        memory_mode: memory_mode.map(str::to_string),
        subscriptions: None,
    };
    let line = protocol::protocol::RolloutLine {
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        item: RolloutItem::SessionMeta(protocol::protocol::SessionMetaLine { meta, git }),
    };
    let mut contents = serde_json::to_string(&line).expect("serialize session meta");
    contents.push('\n');
    std::fs::write(path.as_path(), contents).expect("write rollout");
    path
}

#[tokio::test]
async fn reconcile_rollout_preserves_existing_identity_and_restores_followups() {
    let home = TempDir::new().expect("temp dir");
    let codex_home = home.path().to_path_buf();
    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let rollout_path = write_reconcile_rollout(
        codex_home.as_path(),
        uuid,
        Some(protocol::protocol::GitInfo {
            commit_hash: Some(git_info::GitSha::new("rollout-sha")),
            branch: Some("rollout-branch".to_string()),
            repository_url: Some("git@example.com:openai/codex.git".to_string()),
        }),
        Some("polluted"),
        Some(vec![DynamicToolSpec {
            namespace: None,
            name: "tool-0".to_string(),
            description: "description-0".to_string(),
            input_schema: serde_json::json!({"type": "object"}),
            defer_loading: false,
        }]),
    );
    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    let mut existing = state::ThreadMetadataBuilder::new(
        thread_id,
        rollout_path.clone(),
        Utc::now(),
        protocol::protocol::SessionSource::Cli,
    )
    .build("test-provider");
    existing.git_branch = Some("sqlite-branch".to_string());
    runtime
        .upsert_thread(&existing)
        .await
        .expect("existing metadata upsert");

    reconcile_rollout(
        Some(runtime.as_ref()),
        rollout_path.as_path(),
        "test-provider",
        /*builder*/ None,
        &[],
        /*archived_only*/ None,
        /*new_thread_memory_mode*/ None,
    )
    .await;

    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should exist");
    assert_eq!(stored.git_branch.as_deref(), Some("sqlite-branch"));
    assert_eq!(stored.git_sha.as_deref(), Some("rollout-sha"));
    assert_eq!(
        runtime
            .get_thread_memory_mode(thread_id)
            .await
            .expect("memory mode should load"),
        Some("polluted".to_string())
    );
    assert_eq!(
        runtime
            .get_dynamic_tools(thread_id)
            .await
            .expect("dynamic tools should load")
            .map(|tools| tools.len()),
        Some(1)
    );
}

#[tokio::test]
async fn reconcile_rollout_applies_archived_only() {
    let home = TempDir::new().expect("temp dir");
    let codex_home = home.path().to_path_buf();
    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let rollout_path = write_reconcile_rollout(codex_home.as_path(), uuid, None, None, None);
    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");

    reconcile_rollout(
        Some(runtime.as_ref()),
        rollout_path.as_path(),
        "test-provider",
        /*builder*/ None,
        &[],
        Some(true),
        /*new_thread_memory_mode*/ None,
    )
    .await;

    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should exist");
    assert!(stored.archived_at.is_some());
}

#[tokio::test]
async fn read_repair_fast_path_updates_rollout_path_and_cwd() {
    let home = TempDir::new().expect("temp dir");
    let codex_home = home.path().to_path_buf();
    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let rollout_path = write_reconcile_rollout(codex_home.as_path(), uuid, None, None, None);
    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    let mut existing = state::ThreadMetadataBuilder::new(
        thread_id,
        codex_home.join("stale-rollout.jsonl"),
        Utc::now(),
        protocol::protocol::SessionSource::Cli,
    )
    .build("test-provider");
    existing.cwd = codex_home.join(".");
    runtime
        .upsert_thread(&existing)
        .await
        .expect("existing metadata upsert");

    read_repair_rollout_path(
        Some(runtime.as_ref()),
        Some(thread_id),
        /*archived_only*/ None,
        rollout_path.as_path(),
        Some("test-provider"),
    )
    .await;

    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should exist");
    assert_eq!(stored.rollout_path, rollout_path);
    assert_eq!(stored.cwd, normalize_cwd_for_state_db(&codex_home.join(".")));
    assert_eq!(stored.title, existing.title);
}

#[tokio::test]
async fn read_repair_slow_path_rebuilds_missing_row_from_rollout() {
    let home = TempDir::new().expect("temp dir");
    let codex_home = home.path().to_path_buf();
    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let rollout_path = write_reconcile_rollout(codex_home.as_path(), uuid, None, None, None);
    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");

    read_repair_rollout_path(
        Some(runtime.as_ref()),
        Some(thread_id),
        /*archived_only*/ None,
        rollout_path.as_path(),
        Some("test-provider"),
    )
    .await;

    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should be rebuilt");
    assert_eq!(stored.rollout_path, rollout_path);
}

#[tokio::test]
async fn read_repair_is_a_noop_when_row_already_matches() {
    let home = TempDir::new().expect("temp dir");
    let codex_home = home.path().to_path_buf();
    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let rollout_path = write_reconcile_rollout(codex_home.as_path(), uuid, None, None, None);
    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    reconcile_rollout(
        Some(runtime.as_ref()),
        rollout_path.as_path(),
        "test-provider",
        /*builder*/ None,
        &[],
        /*archived_only*/ None,
        /*new_thread_memory_mode*/ None,
    )
    .await;
    let before = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should exist");

    read_repair_rollout_path(
        Some(runtime.as_ref()),
        Some(thread_id),
        /*archived_only*/ None,
        rollout_path.as_path(),
        Some("test-provider"),
    )
    .await;

    let after = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should exist");
    assert_eq!(before, after);
}

async fn seed_missing_rollout_thread(
    runtime: &state::StateRuntime,
    home: &Path,
    uuid: uuid::Uuid,
    updated_at: DateTime<Utc>,
) -> ThreadId {
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        home.join(format!("sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl")),
        updated_at,
        protocol::protocol::SessionSource::Cli,
    );
    builder.model_provider = Some("test-provider".to_string());
    builder.cwd = home.to_path_buf();
    let metadata = builder.build("test-provider");
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");
    thread_id
}

#[tokio::test]
async fn list_threads_db_keeps_stale_row_with_missing_rollout_path() {
    let home = TempDir::new().expect("temp dir");
    let runtime = state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string())
        .await
        .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let old = Utc::now() - chrono::Duration::seconds(600);
    let thread_id =
        seed_missing_rollout_thread(&runtime, home.path(), uuid::Uuid::new_v4(), old).await;

    let page = list_threads_db(
        Some(runtime.as_ref()),
        home.path(),
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        /*archived*/ false,
        /*search_term*/ None,
        /*validate_rollout_paths*/ true,
    )
    .await
    .expect("list_threads_db should return a page");

    assert!(page.items.is_empty(), "stale path must stay filtered out of the page");
    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("state db lookup should succeed")
        .expect("listing must not delete the stale row");
    assert!(stored.rollout_path.ends_with(format!("rollout-2099-01-01T00-00-00-{thread_id}.jsonl")));
}

#[cfg(unix)]
#[tokio::test]
async fn list_threads_db_keeps_row_when_rollout_path_probe_fails() {
    let home = TempDir::new().expect("temp dir");
    let runtime = state::StateRuntime::init(home.path().to_path_buf(), "test-provider".to_string())
        .await
        .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");

    let uuid = uuid::Uuid::new_v4();
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    // A rollout path under a regular file makes `try_exists` fail with ENOTDIR.
    let not_a_dir = home.path().join("not-a-dir");
    std::fs::write(&not_a_dir, b"file").expect("write regular file");
    let rollout_path = not_a_dir.join(format!("rollout-2099-01-01T00-00-00-{uuid}.jsonl"));
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        rollout_path,
        Utc::now() - chrono::Duration::seconds(600),
        protocol::protocol::SessionSource::Cli,
    );
    builder.model_provider = Some("test-provider".to_string());
    builder.cwd = home.path().to_path_buf();
    runtime
        .upsert_thread(&builder.build("test-provider"))
        .await
        .expect("state db upsert should succeed");

    let page = list_threads_db(
        Some(runtime.as_ref()),
        home.path(),
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        SortDirection::Desc,
        &[],
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        /*archived*/ false,
        /*search_term*/ None,
        /*validate_rollout_paths*/ true,
    )
    .await
    .expect("list_threads_db should return a page");

    assert_eq!(page.items.len(), 1, "probe failure must keep the row visible");
    assert_eq!(page.items[0].id, thread_id);
    assert!(
        runtime
            .get_thread(thread_id)
            .await
            .expect("state db lookup should succeed")
            .is_some()
    );

}
