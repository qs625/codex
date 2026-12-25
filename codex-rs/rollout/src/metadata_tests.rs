#![allow(warnings, clippy::all)]

use super::*;
use chrono::DateTime;
use chrono::NaiveDateTime;
use chrono::Timelike;
use chrono::Utc;
use pretty_assertions::assert_eq;
use protocol::ThreadId;
use protocol::protocol::CompactedItem;
use protocol::protocol::GitInfo;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use state::BackfillStatus;
use state::ThreadMetadataBuilder;
use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;
use tempfile::tempdir;
use uuid::Uuid;

#[tokio::test]
async fn extract_metadata_from_rollout_uses_session_meta() {
    let dir = tempdir().expect("tempdir");
    let uuid = Uuid::new_v4();
    let id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let path = dir
        .path()
        .join(format!("rollout-2026-01-27T12-34-56-{uuid}.jsonl"));

    let session_meta = SessionMeta {
        id,
        forked_from_id: None,
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        cwd: dir.path().to_path_buf(),
        originator: "cli".to_string(),
        cli_version: "0.0.0".to_string(),
        source: SessionSource::default(),
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        model_provider: Some("openai".to_string()),
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: None,
    };
    let session_meta_line = SessionMetaLine {
        meta: session_meta,
        git: None,
    };
    let rollout_line = RolloutLine {
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        item: RolloutItem::SessionMeta(session_meta_line.clone()),
    };
    let json = serde_json::to_string(&rollout_line).expect("rollout json");
    let mut file = File::create(&path).expect("create rollout");
    writeln!(file, "{json}").expect("write rollout");

    let outcome = extract_metadata_from_rollout(&path, "openai")
        .await
        .expect("extract");

    let builder = builder_from_session_meta(&session_meta_line, path.as_path()).expect("builder");
    let mut expected = builder.build("openai");
    apply_rollout_item(&mut expected, &rollout_line.item, "openai");
    expected.updated_at = file_modified_time_utc(&path).await.expect("mtime");

    assert_eq!(outcome.metadata, expected);
    assert_eq!(outcome.memory_mode, None);
    assert_eq!(outcome.parse_errors, 0);
}

#[tokio::test]
async fn extract_metadata_from_rollout_returns_latest_memory_mode() {
    let dir = tempdir().expect("tempdir");
    let uuid = Uuid::new_v4();
    let id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
    let path = dir
        .path()
        .join(format!("rollout-2026-01-27T12-34-56-{uuid}.jsonl"));

    let session_meta = SessionMeta {
        id,
        forked_from_id: None,
        timestamp: "2026-01-27T12:34:56Z".to_string(),
        cwd: dir.path().to_path_buf(),
        originator: "cli".to_string(),
        cli_version: "0.0.0".to_string(),
        source: SessionSource::default(),
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        model_provider: Some("openai".to_string()),
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: None,
    };
    let polluted_meta = SessionMeta {
        memory_mode: Some("polluted".to_string()),
        ..session_meta.clone()
    };
    let lines = vec![
        RolloutLine {
            timestamp: "2026-01-27T12:34:56Z".to_string(),
            item: RolloutItem::SessionMeta(SessionMetaLine {
                meta: session_meta,
                git: None,
            }),
        },
        RolloutLine {
            timestamp: "2026-01-27T12:35:00Z".to_string(),
            item: RolloutItem::SessionMeta(SessionMetaLine {
                meta: polluted_meta,
                git: None,
            }),
        },
    ];
    let mut file = File::create(&path).expect("create rollout");
    for line in lines {
        writeln!(
            file,
            "{}",
            serde_json::to_string(&line).expect("serialize rollout line")
        )
        .expect("write rollout line");
    }

    let outcome = extract_metadata_from_rollout(&path, "openai")
        .await
        .expect("extract");

    assert_eq!(outcome.memory_mode.as_deref(), Some("polluted"));
}

#[test]
fn builder_from_items_falls_back_to_uuid_and_mtime() {
    let dir = tempdir().expect("tempdir");
    let uuid = Uuid::new_v4();
    let path = dir
        .path()
        .join(format!("rollout-{uuid}__reviewer__self-owner.jsonl"));
    std::fs::write(&path, "").expect("write rollout");
    let items = vec![RolloutItem::Compacted(CompactedItem {
        message: "noop".to_string(),
        replacement_history: None,
        visible_replacement_history_len: None,
    })];

    let builder = builder_from_items(items.as_slice(), path.as_path()).expect("builder");
    let created_at = DateTime::<Utc>::from(
        std::fs::metadata(path.as_path())
            .expect("metadata")
            .modified()
            .expect("mtime"),
    )
    .with_nanosecond(0)
    .expect("nanosecond");
    let expected = ThreadMetadataBuilder::new(
        ThreadId::from_string(&uuid.to_string()).expect("thread id"),
        path,
        created_at,
        SessionSource::default(),
    );

    assert_eq!(builder, expected);
}

#[tokio::test]
async fn backfill_sessions_resumes_from_watermark_and_marks_complete() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path().to_path_buf();
    let first_uuid = Uuid::new_v4();
    let second_uuid = Uuid::new_v4();
    let first_path = write_rollout_in_sessions(
        codex_home.as_path(),
        "2026-01-27T12-34-56",
        "2026-01-27T12:34:56Z",
        first_uuid,
        /*git*/ None,
    );
    let second_path = write_rollout_in_sessions(
        codex_home.as_path(),
        "2026-01-27T12-35-56",
        "2026-01-27T12:35:56Z",
        second_uuid,
        /*git*/ None,
    );

    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    let first_watermark = backfill_watermark_for_path(codex_home.as_path(), first_path.as_path());
    runtime.mark_backfill_running().await.expect("mark running");
    runtime
        .checkpoint_backfill(first_watermark.as_str())
        .await
        .expect("checkpoint first watermark");
    tokio::time::sleep(std::time::Duration::from_secs(
        (BACKFILL_LEASE_SECONDS + 1) as u64,
    ))
    .await;

    backfill_sessions(runtime.as_ref(), codex_home.as_path(), "test-provider").await;

    let first_id = ThreadId::from_string(&first_uuid.to_string()).expect("first thread id");
    let second_id = ThreadId::from_string(&second_uuid.to_string()).expect("second thread id");
    assert_eq!(
        runtime
            .get_thread(first_id)
            .await
            .expect("get first thread"),
        None
    );
    assert!(
        runtime
            .get_thread(second_id)
            .await
            .expect("get second thread")
            .is_some()
    );

    let state = runtime
        .get_backfill_state()
        .await
        .expect("get backfill state");
    assert_eq!(state.status, BackfillStatus::Complete);
    assert_eq!(
        state.last_watermark,
        Some(backfill_watermark_for_path(
            codex_home.as_path(),
            second_path.as_path()
        ))
    );
    assert!(state.last_success_at.is_some());
}

#[tokio::test]
async fn backfill_sessions_does_not_advance_watermark_past_failed_rollout() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path().to_path_buf();
    let good_uuid = Uuid::new_v4();
    let bad_uuid = Uuid::new_v4();
    let good_path = write_rollout_in_sessions(
        codex_home.as_path(),
        "2026-01-27T12-34-56",
        "2026-01-27T12:34:56Z",
        good_uuid,
        /*git*/ None,
    );
    let bad_path = write_rollout_in_sessions(
        codex_home.as_path(),
        "2026-01-27T12-35-56",
        "2026-01-27T12:35:56Z",
        bad_uuid,
        /*git*/ None,
    );
    // Corrupt the second rollout so extraction fails after the first succeeds.
    std::fs::write(&bad_path, "not json
").expect("corrupt rollout");

    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    backfill_sessions(runtime.as_ref(), codex_home.as_path(), "test-provider").await;

    let good_id = ThreadId::from_string(&good_uuid.to_string()).expect("good thread id");
    assert!(
        runtime
            .get_thread(good_id)
            .await
            .expect("get good thread")
            .is_some(),
        "the good rollout is still backfilled"
    );
    let state = runtime
        .get_backfill_state()
        .await
        .expect("get backfill state");
    assert_eq!(state.status, BackfillStatus::Running);
    assert_eq!(
        state.last_watermark,
        None,
        "watermark must not move past the failed rollout"
    );
    let _ = good_path;
}

#[tokio::test]
async fn backfill_sessions_preserves_existing_git_branch_and_fills_missing_git_fields() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path().to_path_buf();
    let thread_uuid = Uuid::new_v4();
    let rollout_path = write_rollout_in_sessions(
        codex_home.as_path(),
        "2026-01-27T12-34-56",
        "2026-01-27T12:34:56Z",
        thread_uuid,
        Some(GitInfo {
            commit_hash: Some(git_info::GitSha::new("rollout-sha")),
            branch: Some("rollout-branch".to_string()),
            repository_url: Some("git@example.com:openai/codex.git".to_string()),
        }),
    );

    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");
    let thread_id = ThreadId::from_string(&thread_uuid.to_string()).expect("thread id");
    let mut existing = extract_metadata_from_rollout(&rollout_path, "test-provider")
        .await
        .expect("extract")
        .metadata;
    existing.git_sha = None;
    existing.git_branch = Some("sqlite-branch".to_string());
    existing.git_origin_url = None;
    runtime
        .upsert_thread(&existing)
        .await
        .expect("existing metadata upsert");

    backfill_sessions(runtime.as_ref(), codex_home.as_path(), "test-provider").await;

    let persisted = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread exists");
    assert_eq!(persisted.git_sha.as_deref(), Some("rollout-sha"));
    assert_eq!(persisted.git_branch.as_deref(), Some("sqlite-branch"));
    assert_eq!(
        persisted.git_origin_url.as_deref(),
        Some("git@example.com:openai/codex.git")
    );
}

#[tokio::test]
async fn backfill_sessions_normalizes_cwd_before_upsert() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path().to_path_buf();
    let thread_uuid = Uuid::new_v4();
    let session_cwd = codex_home.join(".");
    let rollout_path = write_rollout_in_sessions_with_cwd(
        codex_home.as_path(),
        "2026-01-27T12-34-56",
        "2026-01-27T12:34:56Z",
        thread_uuid,
        session_cwd.clone(),
        /*git*/ None,
    );

    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");

    backfill_sessions(runtime.as_ref(), codex_home.as_path(), "test-provider").await;

    let thread_id = ThreadId::from_string(&thread_uuid.to_string()).expect("thread id");
    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should be backfilled");

    assert_eq!(stored.rollout_path, rollout_path);
    assert_eq!(stored.cwd, normalize_cwd_for_state_db(&session_cwd));
}

#[tokio::test]
async fn backfill_sessions_reads_legacy_flat_segmented_head() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path().to_path_buf();
    let thread_uuid = Uuid::new_v4();
    let base_path = write_rollout_in_sessions_with_cwd(
        codex_home.as_path(),
        "2026-01-27T12-34-56",
        "2026-01-27T12:34:56Z",
        thread_uuid,
        codex_home.join("base-cwd"),
        /*git*/ None,
    );
    let base_stem = base_path.file_stem().expect("base stem").to_string_lossy();
    let head_path = base_path
        .parent()
        .expect("sessions dir")
        .join(format!("{base_stem}.compact-000001.jsonl"));
    let head_cwd = codex_home.join("head-cwd");
    write_rollout_at_path(
        head_path.as_path(),
        "2026-01-27T12:35:00Z",
        thread_uuid,
        head_cwd.clone(),
        /*git*/ None,
    );
    std::fs::write(
        crate::recorder::segment_manifest_path_for_rollout(base_path.as_path()),
        serde_json::json!({
            "version": 1,
            "thread_id": thread_uuid,
            "head": head_path.file_name().expect("head file name").to_string_lossy(),
            "segments": [
                base_path.file_name().expect("base file name").to_string_lossy(),
                head_path.file_name().expect("head file name").to_string_lossy()
            ],
            "updated_at": "2026-01-27T12:35:00Z"
        })
        .to_string(),
    )
    .expect("write manifest");

    let runtime = state::StateRuntime::init(codex_home.clone(), "test-provider".to_string())
        .await
        .expect("initialize runtime");

    backfill_sessions(runtime.as_ref(), codex_home.as_path(), "test-provider").await;

    let thread_id = ThreadId::from_string(&thread_uuid.to_string()).expect("thread id");
    let stored = runtime
        .get_thread(thread_id)
        .await
        .expect("get thread")
        .expect("thread should be backfilled");

    assert_eq!(stored.rollout_path, head_path);
    assert_eq!(stored.cwd, normalize_cwd_for_state_db(&head_cwd));
}

fn write_rollout_in_sessions(
    codex_home: &Path,
    filename_ts: &str,
    event_ts: &str,
    thread_uuid: Uuid,
    git: Option<GitInfo>,
) -> PathBuf {
    write_rollout_in_sessions_with_cwd(
        codex_home,
        filename_ts,
        event_ts,
        thread_uuid,
        codex_home.to_path_buf(),
        git,
    )
}

fn write_rollout_in_sessions_with_cwd(
    codex_home: &Path,
    filename_ts: &str,
    event_ts: &str,
    thread_uuid: Uuid,
    cwd: PathBuf,
    git: Option<GitInfo>,
) -> PathBuf {
    let sessions_dir = codex_home.join("sessions");
    std::fs::create_dir_all(sessions_dir.as_path()).expect("create sessions dir");
    let path = sessions_dir.join(format!("rollout-{filename_ts}-{thread_uuid}.jsonl"));
    write_rollout_at_path(path.as_path(), event_ts, thread_uuid, cwd, git);
    path
}

fn write_rollout_at_path(
    path: &Path,
    event_ts: &str,
    thread_uuid: Uuid,
    cwd: PathBuf,
    git: Option<GitInfo>,
) {
    let session_meta = SessionMeta {
        id: ThreadId::from_string(&thread_uuid.to_string()).expect("thread id"),
        forked_from_id: None,
        timestamp: event_ts.to_string(),
        cwd,
        originator: "cli".to_string(),
        cli_version: "0.0.0".to_string(),
        source: SessionSource::default(),
        thread_source: None,
        root_thread_mode: None,
        agent_nickname: None,
        agent_role: None,
        model_provider: Some("test-provider".to_string()),
        base_instructions: None,
        dynamic_tools: None,
        memory_mode: None,
        subscriptions: None,
    };
    let session_meta_line = SessionMetaLine {
        meta: session_meta,
        git,
    };
    let rollout_line = RolloutLine {
        timestamp: event_ts.to_string(),
        item: RolloutItem::SessionMeta(session_meta_line),
    };
    let json = serde_json::to_string(&rollout_line).expect("serialize rollout");
    let mut file = File::create(&path).expect("create rollout");
    writeln!(file, "{json}").expect("write rollout");
}

#[tokio::test]
async fn migrate_legacy_session_index_titles_fills_only_uninitialized_titles() {
    let dir = tempdir().expect("tempdir");
    let codex_home = dir.path();
    let runtime = state::StateRuntime::init(
        codex_home.to_path_buf(),
        "test-provider".to_string(),
    )
    .await
    .expect("state runtime");

    // A row whose title is not yet initialized (legacy sidecar-only rename).
    let legacy_uuid = Uuid::from_u128(7001);
    let legacy_id = ThreadId::from_string(&legacy_uuid.to_string()).expect("thread id");
    let mut builder = ThreadMetadataBuilder::new(
        legacy_id,
        codex_home.join("missing-rollout.jsonl"),
        Utc::now(),
        SessionSource::Cli,
    );
    builder.model_provider = Some("test-provider".to_string());
    let mut legacy_metadata = builder.build("test-provider");
    legacy_metadata.title = String::new();
    legacy_metadata.title_initialized = false;
    runtime
        .upsert_thread(&legacy_metadata)
        .await
        .expect("upsert legacy row");

    // A row with an explicit, already-initialized title that must be preserved.
    let named_uuid = Uuid::from_u128(7002);
    let named_id = ThreadId::from_string(&named_uuid.to_string()).expect("thread id");
    let mut named_builder = ThreadMetadataBuilder::new(
        named_id,
        codex_home.join("missing-rollout-2.jsonl"),
        Utc::now(),
        SessionSource::Cli,
    );
    named_builder.model_provider = Some("test-provider".to_string());
    let mut named_metadata = named_builder.build("test-provider");
    named_metadata.title = "Canonical title".to_string();
    named_metadata.title_initialized = true;
    runtime
        .upsert_thread(&named_metadata)
        .await
        .expect("upsert named row");

    // Append-only sidecar: the newest entry per id wins.
    let index = format!(
        "{}\n{}\n{}\n",
        serde_json::json!({"id": legacy_id.to_string(), "thread_name": "Old", "updated_at": "2026-02-01T00:00:00Z"}),
        serde_json::json!({"id": legacy_id.to_string(), "thread_name": "Legacy rename", "updated_at": "2026-03-01T00:00:00Z"}),
        serde_json::json!({"id": named_id.to_string(), "thread_name": "Should not overwrite", "updated_at": "2026-03-02T00:00:00Z"}),
    );
    std::fs::write(codex_home.join(LEGACY_SESSION_INDEX_FILE), index).expect("write sidecar");

    super::migrate_legacy_session_index_titles(runtime.as_ref(), codex_home).await;

    let migrated = runtime
        .get_thread(legacy_id)
        .await
        .expect("read migrated row")
        .expect("migrated row present");
    assert_eq!(migrated.title, "Legacy rename");
    assert!(migrated.title_initialized);

    let preserved = runtime
        .get_thread(named_id)
        .await
        .expect("read named row")
        .expect("named row present");
    assert_eq!(preserved.title, "Canonical title");

    // Idempotent: a second run changes nothing.
    super::migrate_legacy_session_index_titles(runtime.as_ref(), codex_home).await;
    let again = runtime
        .get_thread(legacy_id)
        .await
        .expect("read again")
        .expect("row present");
    assert_eq!(again.title, "Legacy rename");
}
