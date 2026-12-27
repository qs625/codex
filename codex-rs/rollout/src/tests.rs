#![allow(warnings, clippy::all)]
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::fs::File;
use std::fs::FileTimes;
use std::io::Write;
use std::path::Path;
use std::path::PathBuf;

use chrono::TimeZone;
use pretty_assertions::assert_eq;
use tempfile::TempDir;
use time::Duration;
use time::OffsetDateTime;
use time::PrimitiveDateTime;
use time::format_description::FormatItem;
use time::macros::format_description;
use uuid::Uuid;

use crate::INTERACTIVE_SESSION_SOURCES;
use crate::find_thread_path_by_id_str;
use crate::list::Cursor;
use crate::list::ThreadItem;
use crate::list::ThreadSortKey;
use crate::list::ThreadsPage;
use crate::list::get_threads;
use crate::list::read_head_for_summary;
use crate::list::read_thread_item_from_rollout;
use anyhow::Result;
use protocol::ThreadId;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadGoal;
use protocol::protocol::ThreadGoalStatus;
use protocol::protocol::ThreadGoalUpdatedEvent;
use protocol::protocol::ThreadSource;
use protocol::protocol::UserMessageEvent;

const NO_SOURCE_FILTER: &[SessionSource] = &[];
const TEST_PROVIDER: &str = "test-provider";

fn provider_vec(providers: &[&str]) -> Vec<String> {
    providers
        .iter()
        .map(std::string::ToString::to_string)
        .collect()
}

fn thread_id_from_uuid(uuid: Uuid) -> ThreadId {
    ThreadId::from_string(&uuid.to_string()).expect("valid thread id")
}

async fn insert_state_db_thread(
    home: &Path,
    thread_id: ThreadId,
    rollout_path: &Path,
    archived: bool,
) -> crate::state_db::StateDbHandle {
    let runtime = state::StateRuntime::init(home.to_path_buf(), TEST_PROVIDER.to_string())
        .await
        .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");
    let created_at = chrono::Utc
        .with_ymd_and_hms(2025, 1, 3, 12, 0, 0)
        .single()
        .expect("valid datetime");
    let mut builder = state::ThreadMetadataBuilder::new(
        thread_id,
        rollout_path.to_path_buf(),
        created_at,
        SessionSource::Cli,
    );
    builder.model_provider = Some(TEST_PROVIDER.to_string());
    builder.cwd = home.to_path_buf();
    if archived {
        builder.archived_at = Some(created_at);
    }
    let mut metadata = builder.build(TEST_PROVIDER);
    metadata.first_user_message = Some("Hello from user".to_string());
    metadata.preview = metadata.first_user_message.clone();
    runtime
        .upsert_thread(&metadata)
        .await
        .expect("state db upsert should succeed");
    runtime
}

// TODO(jif) fix
// #[tokio::test]
// async fn list_threads_prefers_state_db_when_available() {
//     let temp = TempDir::new().unwrap();
//     let home = temp.path();
//     let fs_uuid = Uuid::from_u128(101);
//     write_session_file(
//         home,
//         "2025-01-03T13-00-00",
//         fs_uuid,
//         1,
//         Some(SessionSource::Cli),
//     )
//     .unwrap();
//
//     let db_uuid = Uuid::from_u128(102);
//     let db_thread_id = ThreadId::from_string(&db_uuid.to_string()).expect("valid thread id");
//     let db_rollout_path = home.join(format!(
//         "sessions/2025/01/03/rollout-2025-01-03T12-00-00-{db_uuid}.jsonl"
//     ));
//     insert_state_db_thread(home, db_thread_id, db_rollout_path.as_path(), false).await;
//
//     let page = RolloutRecorder::list_threads(
//         home,
//         10,
//         None,
//         ThreadSortKey::CreatedAt,
//         NO_SOURCE_FILTER,
//         None,
//         TEST_PROVIDER,
//     )
//     .await
//     .expect("thread listing should succeed");
//
//     assert_eq!(page.items.len(), 1);
//     assert_eq!(page.items[0].path, db_rollout_path);
//     assert_eq!(page.items[0].thread_id, Some(db_thread_id));
//     assert_eq!(page.items[0].cwd, Some(home.to_path_buf()));
//     assert_eq!(
//         page.items[0].first_user_message.as_deref(),
//         Some("Hello from user")
//     );
// }

// #[tokio::test]
// async fn list_threads_db_excludes_archived_entries() {
//     let temp = TempDir::new().unwrap();
//     let home = temp.path();
//     let sessions_root = home.join("sessions/2025/01/03");
//     let archived_root = home.join("archived_sessions");
//     fs::create_dir_all(&sessions_root).unwrap();
//     fs::create_dir_all(&archived_root).unwrap();
//
//     let active_uuid = Uuid::from_u128(211);
//     let active_thread_id =
//         ThreadId::from_string(&active_uuid.to_string()).expect("valid active thread id");
//     let active_rollout_path =
//         sessions_root.join(format!("rollout-2025-01-03T12-00-00-{active_uuid}.jsonl"));
//     insert_state_db_thread(home, active_thread_id, active_rollout_path.as_path(), false).await;
//
//     let archived_uuid = Uuid::from_u128(212);
//     let archived_thread_id =
//         ThreadId::from_string(&archived_uuid.to_string()).expect("valid archived thread id");
//     let archived_rollout_path =
//         archived_root.join(format!("rollout-2025-01-03T11-00-00-{archived_uuid}.jsonl"));
//     insert_state_db_thread(
//         home,
//         archived_thread_id,
//         archived_rollout_path.as_path(),
//         true,
//     )
//     .await;
//
//     let page = RolloutRecorder::list_threads(
//         home,
//         10,
//         None,
//         ThreadSortKey::CreatedAt,
//         NO_SOURCE_FILTER,
//         None,
//         TEST_PROVIDER,
//     )
//     .await
//     .expect("thread listing should succeed");
//
//     assert_eq!(page.items.len(), 1);
//     assert_eq!(page.items[0].path, active_rollout_path);
// }

// #[tokio::test]
// async fn list_threads_falls_back_to_files_when_state_db_is_unavailable() {
//     let temp = TempDir::new().unwrap();
//     let home = temp.path();
//     let fs_uuid = Uuid::from_u128(301);
//     write_session_file(
//         home,
//         "2025-01-03T13-00-00",
//         fs_uuid,
//         1,
//         Some(SessionSource::Cli),
//     )
//     .unwrap();
//
//     let page = RolloutRecorder::list_threads(
//         home,
//         10,
//         None,
//         ThreadSortKey::CreatedAt,
//         NO_SOURCE_FILTER,
//         None,
//         TEST_PROVIDER,
//     )
//     .await
//     .expect("thread listing should succeed");
//
//     assert_eq!(page.items.len(), 1);
//     let file_name = page.items[0]
//         .path
//         .file_name()
//         .and_then(|value| value.to_str())
//         .expect("rollout file name should be utf8");
//     assert!(
//         file_name.contains(&fs_uuid.to_string()),
//         "expected file path from filesystem listing, got: {file_name}"
//     );
// }

#[tokio::test]
async fn find_thread_path_falls_back_when_db_path_is_stale() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(302);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    write_session_file(
        home,
        ts,
        uuid,
        /*num_records*/ 1,
        Some(SessionSource::Cli),
    )
    .unwrap();
    let fs_rollout_path = home.join(format!("sessions/2025/01/03/rollout-{ts}-{uuid}.jsonl"));

    let stale_db_path = home.join(format!(
        "sessions/2099/01/01/rollout-2099-01-01T00-00-00-{uuid}.jsonl"
    ));
    let runtime = insert_state_db_thread(
        home,
        thread_id,
        stale_db_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(found, Some(fs_rollout_path.clone()));
    assert_state_db_rollout_path(home, thread_id, Some(fs_rollout_path.as_path())).await;
}

#[tokio::test]
async fn find_thread_path_falls_back_when_db_path_points_to_another_thread() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(304);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    write_session_file(
        home,
        ts,
        uuid,
        /*num_records*/ 1,
        Some(SessionSource::Cli),
    )
    .unwrap();
    let fs_rollout_path = home.join(format!("sessions/2025/01/03/rollout-{ts}-{uuid}.jsonl"));

    let other_uuid = Uuid::from_u128(1304);
    let other_ts = "2025-01-04T13-00-00";
    write_session_file(
        home,
        other_ts,
        other_uuid,
        /*num_records*/ 1,
        Some(SessionSource::Cli),
    )
    .unwrap();
    let stale_db_path = home.join(format!(
        "sessions/2025/01/04/rollout-{other_ts}-{other_uuid}.jsonl"
    ));
    let runtime = insert_state_db_thread(
        home,
        thread_id,
        stale_db_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(found, Some(fs_rollout_path.clone()));
    assert_state_db_rollout_path(home, thread_id, Some(fs_rollout_path.as_path())).await;
}

/// Write a rollout file whose `session_meta.id` is `foreign_id` (used to model a
/// compact head that was written with a foreign thread's metadata).
fn write_session_file_with_meta_id_at_path(
    root: &Path,
    path: &Path,
    ts_str: &str,
    foreign_id: Uuid,
) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().expect("rollout parent"))?;
    let mut file = File::create(path)?;
    let created_at = "2025-01-03T13:00:00Z".to_string();
    let session_meta = SessionMetaLine {
        meta: SessionMeta {
            id: thread_id_from_uuid(foreign_id),
            forked_from_id: None,
            timestamp: ts_str.to_string(),
            cwd: root.to_path_buf(),
            originator: "test_originator".to_string(),
            cli_version: "test_version".to_string(),
            agent_nickname: None,
            agent_role: None,
                source: SessionSource::Cli,
            thread_source: None,
            root_thread_mode: None,
            model_provider: Some(TEST_PROVIDER.to_string()),
            base_instructions: None,
            dynamic_tools: None,
            memory_mode: None,
            subscriptions: None,
        },
        git: None,
    };
    writeln!(
        file,
        "{}",
        serde_json::to_string(&RolloutLine {
            timestamp: created_at.clone(),
            item: RolloutItem::SessionMeta(session_meta),
        })
        .unwrap()
    )?;
    writeln!(
        file,
        "{}",
        serde_json::to_string(&RolloutLine {
            timestamp: created_at,
            item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "foreign".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
        })
        .unwrap()
    )?;
    Ok(())
}

/// DB points at a directory-layout compact head whose `session_meta.id` is a
/// foreign thread, while the container's base `rollout.jsonl` verifies. The
/// lookup must return the verified base and repair the DB to it.
#[tokio::test]
async fn find_thread_path_mismatched_head_recovers_base_and_repairs() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(400);
    let foreign_uuid = Uuid::from_u128(1400);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    let container = home
        .join("sessions/2025/01/03")
        .join(format!("rollout-{ts}-{uuid}"));
    let base_path = container.join("rollout.jsonl");
    let head_path = container.join("compact-000001.jsonl");
    // Base verifies; compact head carries a foreign id (the defect).
    write_session_file_at_path(home, &base_path, ts, uuid, Some(SessionSource::Cli)).unwrap();
    write_session_file_with_meta_id_at_path(home, &head_path, ts, foreign_uuid).unwrap();
    fs::write(
        container.join("segments.json"),
        serde_json::json!({
            "version": 1,
            "thread_id": thread_id,
            "head": "compact-000001.jsonl",
            "segments": ["rollout.jsonl", "compact-000001.jsonl"],
            "updated_at": "2025-01-03T13:00:00Z"
        })
        .to_string(),
    )
    .unwrap();

    // DB points at the foreign-meta head.
    let runtime = insert_state_db_thread(
        home,
        thread_id,
        head_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(
        found,
        Some(base_path.clone()),
        "must return the verified base segment, not the foreign head"
    );
    // Repair must move the DB mapping to the verified base so it self-heals.
    assert_state_db_rollout_path(home, thread_id, Some(base_path.as_path())).await;
}

/// DB points at a foreign-meta head and no verifying file exists (the base is
/// missing). The lookup must return None, never the foreign file.
#[tokio::test]
async fn find_thread_path_mismatched_head_without_verified_file_returns_none() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(401);
    let foreign_uuid = Uuid::from_u128(1401);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    let container = home
        .join("sessions/2025/01/03")
        .join(format!("rollout-{ts}-{uuid}"));
    let head_path = container.join("compact-000001.jsonl");
    // Only the foreign head exists; no base segment to recover to.
    write_session_file_with_meta_id_at_path(home, &head_path, ts, foreign_uuid).unwrap();

    let runtime = insert_state_db_thread(
        home,
        thread_id,
        head_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(
        found, None,
        "must not return a path whose session_meta belongs to another thread"
    );
}

/// A flat rollout file is named by thread id; a file-search hit is a normal
/// match even when its leading `session_meta.id` is a foreign thread (a corrupt
/// file). The lookup must return it unchanged so downstream can validate and
/// reject the leading record, rather than treating the thread as missing.
#[tokio::test]
async fn find_thread_path_returns_flat_file_with_foreign_leading_meta_unchanged() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(403);
    let foreign_uuid = Uuid::from_u128(1403);
    let ts = "2025-01-03T13-00-00";
    let flat_path = home.join(format!("sessions/2025/01/03/rollout-{ts}-{uuid}.jsonl"));
    // File name carries the requested id, but the leading meta is foreign.
    write_session_file_with_meta_id_at_path(home, &flat_path, ts, foreign_uuid).unwrap();

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), /*state_db_ctx*/ None)
        .await
        .expect("lookup should succeed");
    assert_eq!(
        found,
        Some(flat_path.clone()),
        "flat rollout files are returned unchanged; the leading meta is validated downstream"
    );
}

/// A DB path that exists but cannot be verified (unreadable/corrupt) must never
/// be returned as a fallback, even if file search finds nothing.
#[tokio::test]
async fn find_thread_path_does_not_return_unverified_db_path() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(402);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let db_rollout_path = home.join("sessions/2025/01/03/corrupt.jsonl");
    fs::create_dir_all(db_rollout_path.parent().expect("rollout parent")).unwrap();
    // Empty file: read_session_meta_line fails, so ownership cannot be verified.
    fs::write(&db_rollout_path, "").unwrap();

    let runtime = insert_state_db_thread(
        home,
        thread_id,
        db_rollout_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(
        found, None,
        "an unverifiable DB path must not be returned as a fallback"
    );
}

#[tokio::test]
async fn find_thread_path_repairs_missing_db_row_after_filesystem_fallback() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(303);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    write_session_file(
        home,
        ts,
        uuid,
        /*num_records*/ 1,
        Some(SessionSource::Cli),
    )
    .unwrap();
    let fs_rollout_path = home.join(format!("sessions/2025/01/03/rollout-{ts}-{uuid}.jsonl"));

    // Create an empty state DB so lookup takes the DB-first path and then falls back to files.
    let runtime = state::StateRuntime::init(home.to_path_buf(), TEST_PROVIDER.to_string())
        .await
        .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(found, Some(fs_rollout_path.clone()));
    assert_state_db_rollout_path(home, thread_id, Some(fs_rollout_path.as_path())).await;
}

#[tokio::test]
async fn find_thread_path_normalizes_directory_layout_fallback_to_head_segment() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(306);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let ts = "2025-01-03T13-00-00";
    let container = home
        .join("sessions/2025/01/03")
        .join(format!("rollout-{ts}-{uuid}"));
    fs::create_dir_all(&container).unwrap();
    let base_path = container.join("rollout.jsonl");
    let head_path = container.join("compact-000001.jsonl");
    write_session_file_at_path(home, &base_path, ts, uuid, Some(SessionSource::Cli)).unwrap();
    write_session_file_at_path(home, &head_path, ts, uuid, Some(SessionSource::Cli)).unwrap();
    fs::write(
        container.join("segments.json"),
        serde_json::json!({
            "version": 1,
            "thread_id": thread_id,
            "head": "compact-000001.jsonl",
            "segments": ["rollout.jsonl", "compact-000001.jsonl"],
            "updated_at": "2025-01-03T13:00:00Z"
        })
        .to_string(),
    )
    .unwrap();

    let runtime = state::StateRuntime::init(home.to_path_buf(), TEST_PROVIDER.to_string())
        .await
        .expect("state db should initialize");
    runtime
        .mark_backfill_complete(/*last_watermark*/ None)
        .await
        .expect("backfill should be complete");

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(found, Some(head_path.clone()));
    assert_state_db_rollout_path(home, thread_id, Some(head_path.as_path())).await;
}

#[tokio::test]
async fn read_thread_item_from_explicit_directory_segment_keeps_exact_path() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(307);
    let ts = "2025-01-03T13-00-00";
    let container = home
        .join("sessions/2025/01/03")
        .join(format!("rollout-{ts}-{uuid}"));
    fs::create_dir_all(&container).unwrap();
    let base_path = container.join("rollout.jsonl");
    let head_path = container.join("compact-000001.jsonl");
    write_session_file_at_path(home, &base_path, ts, uuid, Some(SessionSource::Cli)).unwrap();
    write_session_file_at_path(home, &head_path, ts, uuid, Some(SessionSource::Cli)).unwrap();
    fs::write(
        container.join("segments.json"),
        serde_json::json!({
            "version": 1,
            "thread_id": thread_id_from_uuid(uuid),
            "head": "compact-000001.jsonl",
            "segments": ["rollout.jsonl", "compact-000001.jsonl"],
            "updated_at": "2025-01-03T13:00:00Z"
        })
        .to_string(),
    )
    .unwrap();

    let item = read_thread_item_from_rollout(base_path.clone())
        .await
        .expect("read explicit segment");

    assert_eq!(item.path, base_path);
    assert_eq!(item.thread_id, Some(thread_id_from_uuid(uuid)));
}

#[tokio::test]
async fn find_thread_path_accepts_existing_state_db_path_without_canonical_filename() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(305);
    let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
    let db_rollout_path = home.join("sessions/2025/01/03/custom-rollout-name.jsonl");
    // The DB path may use a non-canonical filename; it is still accepted as long
    // as its session_meta verifies the requested thread (the lookup now refuses
    // to return a path it cannot verify).
    write_session_file_at_path(
        home,
        &db_rollout_path,
        "2025-01-03T13-00-00",
        uuid,
        Some(SessionSource::Cli),
    )
    .unwrap();
    let runtime = insert_state_db_thread(
        home,
        thread_id,
        db_rollout_path.as_path(),
        /*archived*/ false,
    )
    .await;

    let found = find_thread_path_by_id_str(home, &uuid.to_string(), Some(runtime.as_ref()))
        .await
        .expect("lookup should succeed");
    assert_eq!(found, Some(db_rollout_path));
}

async fn assert_state_db_rollout_path(
    home: &Path,
    thread_id: ThreadId,
    expected_path: Option<&Path>,
) {
    let runtime = state::StateRuntime::init(home.to_path_buf(), TEST_PROVIDER.to_string())
        .await
        .expect("state db should initialize");
    let path = runtime
        .find_rollout_path_by_id(thread_id, Some(false))
        .await
        .expect("state db lookup should succeed");
    assert_eq!(path.as_deref(), expected_path);
}

fn write_session_file(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    num_records: usize,
    source: Option<SessionSource>,
) -> std::io::Result<(OffsetDateTime, Uuid)> {
    write_session_file_with_provider(
        root,
        ts_str,
        uuid,
        num_records,
        source,
        Some("test-provider"),
    )
}

fn write_session_file_with_provider(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    num_records: usize,
    source: Option<SessionSource>,
    model_provider: Option<&str>,
) -> std::io::Result<(OffsetDateTime, Uuid)> {
    write_session_file_with_provider_and_thread_source(
        root,
        ts_str,
        uuid,
        num_records,
        source,
        model_provider,
        None,
    )
}

fn write_session_file_with_provider_and_thread_source(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    num_records: usize,
    source: Option<SessionSource>,
    model_provider: Option<&str>,
    thread_source: Option<ThreadSource>,
) -> std::io::Result<(OffsetDateTime, Uuid)> {
    let format: &[FormatItem] =
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
    let dt = PrimitiveDateTime::parse(ts_str, format)
        .unwrap()
        .assume_utc();
    let dir = root
        .join("sessions")
        .join(format!("{:04}", dt.year()))
        .join(format!("{:02}", u8::from(dt.month())))
        .join(format!("{:02}", dt.day()));
    fs::create_dir_all(&dir)?;

    let filename = format!("rollout-{ts_str}-{uuid}.jsonl");
    let file_path = dir.join(filename);
    let mut file = File::create(file_path)?;

    let mut payload = serde_json::json!({
        "id": uuid,
        "timestamp": ts_str,
        "cwd": ".",
        "originator": "test_originator",
        "cli_version": "test_version",
        "base_instructions": null,
    });

    if let Some(source) = source {
        payload["source"] = serde_json::to_value(source).unwrap();
    }
    if let Some(provider) = model_provider {
        payload["model_provider"] = serde_json::Value::String(provider.to_string());
    }
    if let Some(thread_source) = thread_source {
        payload["thread_source"] = serde_json::to_value(thread_source).unwrap();
    }

    let meta = serde_json::json!({
        "timestamp": ts_str,
        "type": "session_meta",
        "payload": payload,
    });
    writeln!(file, "{meta}")?;

    // Include at least one user message event to satisfy listing filters
    let user_event = serde_json::json!({
        "timestamp": ts_str,
        "type": "event_msg",
        "payload": {
            "type": "user_message",
            "message": "Hello from user",
            "kind": "plain"
        }
    });
    writeln!(file, "{user_event}")?;

    for i in 0..num_records {
        let rec = serde_json::json!({
            "record_type": "response",
            "index": i
        });
        writeln!(file, "{rec}")?;
    }
    let times = FileTimes::new().set_modified(dt.into());
    file.set_times(times)?;
    Ok((dt, uuid))
}

fn write_session_file_at_path(
    root: &Path,
    path: &Path,
    ts_str: &str,
    uuid: Uuid,
    source: Option<SessionSource>,
) -> std::io::Result<()> {
    fs::create_dir_all(path.parent().expect("rollout parent"))?;
    let mut file = File::create(path)?;
    let created_at = ts_str
        .split_once('T')
        .map(|(date, time)| format!("{date}T{}Z", time.replace('-', ":")))
        .unwrap_or_else(|| "2025-01-03T13:00:00Z".to_string());
    let session_meta = SessionMetaLine {
        meta: SessionMeta {
            id: thread_id_from_uuid(uuid),
            forked_from_id: None,
            timestamp: ts_str.to_string(),
            cwd: root.to_path_buf(),
            originator: "test_originator".to_string(),
            cli_version: "test_version".to_string(),
            agent_nickname: None,
            agent_role: None,
                source: source.unwrap_or_default(),
            thread_source: None,
            root_thread_mode: None,
            model_provider: Some(TEST_PROVIDER.to_string()),
            base_instructions: None,
            dynamic_tools: None,
            memory_mode: None,
            subscriptions: None,
        },
        git: None,
    };
    writeln!(
        file,
        "{}",
        serde_json::to_string(&RolloutLine {
            timestamp: created_at.clone(),
            item: RolloutItem::SessionMeta(session_meta),
        })
        .unwrap()
    )?;
    writeln!(
        file,
        "{}",
        serde_json::to_string(&RolloutLine {
            timestamp: created_at,
            item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "Hello from user".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
        })
        .unwrap()
    )?;
    Ok(())
}

fn write_goal_started_session_file(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    objective: &str,
    later_user_message: Option<&str>,
) -> std::io::Result<()> {
    let format: &[FormatItem] =
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
    let dt = PrimitiveDateTime::parse(ts_str, format)
        .unwrap()
        .assume_utc();
    let dir = root
        .join("sessions")
        .join(format!("{:04}", dt.year()))
        .join(format!("{:02}", u8::from(dt.month())))
        .join(format!("{:02}", dt.day()));
    fs::create_dir_all(&dir)?;

    let filename = format!("rollout-{ts_str}-{uuid}.jsonl");
    let file_path = dir.join(filename);
    let mut file = File::create(file_path)?;

    let meta = serde_json::json!({
        "timestamp": ts_str,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts_str,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "vscode",
            "model_provider": "test-provider",
            "base_instructions": null,
        },
    });
    writeln!(file, "{meta}")?;

    let thread_id = thread_id_from_uuid(uuid);
    let goal_event = EventMsg::ThreadGoalUpdated(ThreadGoalUpdatedEvent {
        thread_id,
        turn_id: None,
        goal: ThreadGoal {
            thread_id,
            objective: objective.to_string(),
            status: ThreadGoalStatus::Active,
            token_budget: None,
            tokens_used: 0,
            time_used_seconds: 0,
            created_at: 1,
            updated_at: 1,
        },
    });
    let event = serde_json::json!({
        "timestamp": ts_str,
        "type": "event_msg",
        "payload": goal_event,
    });
    writeln!(file, "{event}")?;

    if let Some(message) = later_user_message {
        let user_event = serde_json::json!({
            "timestamp": ts_str,
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": message,
                "kind": "plain"
            }
        });
        writeln!(file, "{user_event}")?;
    }

    let times = FileTimes::new().set_modified(dt.into());
    file.set_times(times)?;
    Ok(())
}

fn write_session_file_with_delayed_user_event(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    meta_lines_before_user: usize,
) -> std::io::Result<()> {
    let format: &[FormatItem] =
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
    let dt = PrimitiveDateTime::parse(ts_str, format)
        .unwrap()
        .assume_utc();
    let dir = root
        .join("sessions")
        .join(format!("{:04}", dt.year()))
        .join(format!("{:02}", u8::from(dt.month())))
        .join(format!("{:02}", dt.day()));
    fs::create_dir_all(&dir)?;

    let filename = format!("rollout-{ts_str}-{uuid}.jsonl");
    let file_path = dir.join(filename);
    let mut file = File::create(file_path)?;

    for i in 0..meta_lines_before_user {
        let id = if i == 0 {
            uuid
        } else {
            Uuid::from_u128(100 + i as u128)
        };
        let payload = serde_json::json!({
            "id": id,
            "timestamp": ts_str,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "vscode",
            "model_provider": "test-provider",
        });
        let meta = serde_json::json!({
            "timestamp": ts_str,
            "type": "session_meta",
            "payload": payload,
        });
        writeln!(file, "{meta}")?;
    }

    let user_event = serde_json::json!({
        "timestamp": ts_str,
        "type": "event_msg",
        "payload": {"type": "user_message", "message": "Hello from user", "kind": "plain"}
    });
    writeln!(file, "{user_event}")?;

    let times = FileTimes::new().set_modified(dt.into());
    file.set_times(times)?;
    Ok(())
}

fn write_session_file_with_meta_payload(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    payload: serde_json::Value,
) -> std::io::Result<()> {
    let format: &[FormatItem] =
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
    let dt = PrimitiveDateTime::parse(ts_str, format)
        .unwrap()
        .assume_utc();
    let dir = root
        .join("sessions")
        .join(format!("{:04}", dt.year()))
        .join(format!("{:02}", u8::from(dt.month())))
        .join(format!("{:02}", dt.day()));
    fs::create_dir_all(&dir)?;

    let filename = format!("rollout-{ts_str}-{uuid}.jsonl");
    let file_path = dir.join(filename);
    let mut file = File::create(file_path)?;

    let meta = serde_json::json!({
        "timestamp": ts_str,
        "type": "session_meta",
        "payload": payload,
    });
    writeln!(file, "{meta}")?;

    let user_event = serde_json::json!({
        "timestamp": ts_str,
        "type": "event_msg",
        "payload": {"type": "user_message", "message": "Hello from user", "kind": "plain"}
    });
    writeln!(file, "{user_event}")?;

    let times = FileTimes::new().set_modified(dt.into());
    file.set_times(times)?;

    Ok(())
}

#[tokio::test]
async fn test_list_conversations_latest_first() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    // Fixed UUIDs for deterministic expectations
    let u1 = Uuid::from_u128(1);
    let u2 = Uuid::from_u128(2);
    let u3 = Uuid::from_u128(3);

    // Create three sessions across three days
    write_session_file(
        home,
        "2025-01-01T12-00-00",
        u1,
        /*num_records*/ 3,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-01-02T12-00-00",
        u2,
        /*num_records*/ 3,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-01-03T12-00-00",
        u3,
        /*num_records*/ 3,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    // Build expected objects
    let p1 = home
        .join("sessions")
        .join("2025")
        .join("01")
        .join("03")
        .join(format!("rollout-2025-01-03T12-00-00-{u3}.jsonl"));
    let p2 = home
        .join("sessions")
        .join("2025")
        .join("01")
        .join("02")
        .join(format!("rollout-2025-01-02T12-00-00-{u2}.jsonl"));
    let p3 = home
        .join("sessions")
        .join("2025")
        .join("01")
        .join("01")
        .join(format!("rollout-2025-01-01T12-00-00-{u1}.jsonl"));

    let updated_times: Vec<Option<String>> =
        page.items.iter().map(|i| i.updated_at.clone()).collect();

    let expected = ThreadsPage {
        items: vec![
            ThreadItem {
                path: p1,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u3)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-01-03T12-00-00".into()),
                updated_at: updated_times.first().cloned().flatten(),
            },
            ThreadItem {
                path: p2,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u2)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-01-02T12-00-00".into()),
                updated_at: updated_times.get(1).cloned().flatten(),
            },
            ThreadItem {
                path: p3,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u1)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-01-01T12-00-00".into()),
                updated_at: updated_times.get(2).cloned().flatten(),
            },
        ],
        next_cursor: None,
        num_scanned_files: 3,
        reached_scan_cap: false,
    };

    assert_eq!(page, expected);
}

#[tokio::test]
async fn test_list_threads_preserves_thread_source_from_session_meta() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let uuid = Uuid::from_u128(30);
    write_session_file_with_provider_and_thread_source(
        home,
        "2025-01-03T12-00-00",
        uuid,
        /*num_records*/ 3,
        Some(SessionSource::VSCode),
        Some(TEST_PROVIDER),
        Some(ThreadSource::User),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].thread_source, Some(ThreadSource::User));
}

#[tokio::test]
async fn test_pagination_cursor() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    // Fixed UUIDs for deterministic expectations
    let u1 = Uuid::from_u128(11);
    let u2 = Uuid::from_u128(22);
    let u3 = Uuid::from_u128(33);
    let u4 = Uuid::from_u128(44);
    let u5 = Uuid::from_u128(55);

    // Oldest to newest
    write_session_file(
        home,
        "2025-03-01T09-00-00",
        u1,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-03-02T09-00-00",
        u2,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-03-03T09-00-00",
        u3,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-03-04T09-00-00",
        u4,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-03-05T09-00-00",
        u5,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page1 = get_threads(
        home,
        /*page_size*/ 2,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let p5 = home
        .join("sessions")
        .join("2025")
        .join("03")
        .join("05")
        .join(format!("rollout-2025-03-05T09-00-00-{u5}.jsonl"));
    let p4 = home
        .join("sessions")
        .join("2025")
        .join("03")
        .join("04")
        .join(format!("rollout-2025-03-04T09-00-00-{u4}.jsonl"));
    let updated_page1: Vec<Option<String>> =
        page1.items.iter().map(|i| i.updated_at.clone()).collect();
    let expected_cursor1: Cursor =
        serde_json::from_str(&format!("\"2025-03-04T09:00:00Z|{u4}\"")).unwrap();
    let expected_page1 = ThreadsPage {
        items: vec![
            ThreadItem {
                path: p5,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u5)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-03-05T09-00-00".into()),
                updated_at: updated_page1.first().cloned().flatten(),
            },
            ThreadItem {
                path: p4,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u4)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-03-04T09-00-00".into()),
                updated_at: updated_page1.get(1).cloned().flatten(),
            },
        ],
        next_cursor: Some(expected_cursor1.clone()),
        num_scanned_files: 5,
        reached_scan_cap: false,
    };
    assert_eq!(page1, expected_page1);

    let page2 = get_threads(
        home,
        /*page_size*/ 2,
        page1.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let p3 = home
        .join("sessions")
        .join("2025")
        .join("03")
        .join("03")
        .join(format!("rollout-2025-03-03T09-00-00-{u3}.jsonl"));
    let p2 = home
        .join("sessions")
        .join("2025")
        .join("03")
        .join("02")
        .join(format!("rollout-2025-03-02T09-00-00-{u2}.jsonl"));
    let updated_page2: Vec<Option<String>> =
        page2.items.iter().map(|i| i.updated_at.clone()).collect();
    let expected_cursor2: Cursor =
        serde_json::from_str(&format!("\"2025-03-02T09:00:00Z|{u2}\"")).unwrap();
    let expected_page2 = ThreadsPage {
        items: vec![
            ThreadItem {
                path: p3,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u3)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-03-03T09-00-00".into()),
                updated_at: updated_page2.first().cloned().flatten(),
            },
            ThreadItem {
                path: p2,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u2)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some("2025-03-02T09-00-00".into()),
                updated_at: updated_page2.get(1).cloned().flatten(),
            },
        ],
        next_cursor: Some(expected_cursor2.clone()),
        num_scanned_files: 5,
        reached_scan_cap: false,
    };
    assert_eq!(page2, expected_page2);

    let page3 = get_threads(
        home,
        /*page_size*/ 2,
        page2.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let p1 = home
        .join("sessions")
        .join("2025")
        .join("03")
        .join("01")
        .join(format!("rollout-2025-03-01T09-00-00-{u1}.jsonl"));
    let updated_page3: Vec<Option<String>> =
        page3.items.iter().map(|i| i.updated_at.clone()).collect();
    let expected_page3 = ThreadsPage {
        items: vec![ThreadItem {
            path: p1,
            agent_path: None,
            thread_id: Some(thread_id_from_uuid(u1)),
            forked_from_id: None,
            first_user_message: Some("Hello from user".to_string()),
            preview: Some("Hello from user".to_string()),
            title: None,
            cwd: Some(Path::new(".").to_path_buf()),
            git_branch: None,
            git_sha: None,
            git_origin_url: None,
            source: Some(SessionSource::VSCode),
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
                thread_status: None,
            model_provider: Some(TEST_PROVIDER.to_string()),
            cli_version: Some("test_version".to_string()),
            created_at: Some("2025-03-01T09-00-00".into()),
            updated_at: updated_page3.first().cloned().flatten(),
        }],
        next_cursor: None,
        num_scanned_files: 5,
        reached_scan_cap: false,
    };
    assert_eq!(page3, expected_page3);
}

#[tokio::test]
async fn test_list_threads_scans_past_head_for_user_event() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let uuid = Uuid::from_u128(99);
    let ts = "2025-05-01T10-30-00";
    write_session_file_with_delayed_user_event(home, ts, uuid, /*meta_lines_before_user*/ 12)
        .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].thread_id, Some(thread_id_from_uuid(uuid)));
}

#[tokio::test]
async fn test_list_threads_uses_goal_objective_as_preview() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let uuid = Uuid::from_u128(100);
    let ts = "2025-05-02T10-30-00";
    write_goal_started_session_file(
        home,
        ts,
        uuid,
        "optimize the benchmark",
        /*later_user_message*/ None,
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.thread_id, Some(thread_id_from_uuid(uuid)));
    assert_eq!(item.preview.as_deref(), Some("optimize the benchmark"));
    assert_eq!(item.first_user_message, None);
}

#[tokio::test]
async fn test_goal_first_thread_reads_later_user_message() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let uuid = Uuid::from_u128(101);
    let ts = "2025-05-02T10-30-00";
    write_goal_started_session_file(
        home,
        ts,
        uuid,
        "optimize the benchmark",
        Some("run the benchmark"),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(page.items.len(), 1);
    let item = &page.items[0];
    assert_eq!(item.thread_id, Some(thread_id_from_uuid(uuid)));
    assert_eq!(item.preview.as_deref(), Some("optimize the benchmark"));
    assert_eq!(
        item.first_user_message.as_deref(),
        Some("run the benchmark")
    );
}

#[tokio::test]
async fn test_get_thread_contents() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let uuid = Uuid::new_v4();
    let ts = "2025-04-01T10-30-00";
    write_session_file(
        home,
        ts,
        uuid,
        /*num_records*/ 2,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let path = &page.items[0].path;

    let content = tokio::fs::read_to_string(path).await.unwrap();

    // Page equality (single item)
    let expected_path = home
        .join("sessions")
        .join("2025")
        .join("04")
        .join("01")
        .join(format!("rollout-2025-04-01T10-30-00-{uuid}.jsonl"));
    let expected_page = ThreadsPage {
        items: vec![ThreadItem {
            path: expected_path,
            agent_path: None,
            thread_id: Some(thread_id_from_uuid(uuid)),
            forked_from_id: None,
            first_user_message: Some("Hello from user".to_string()),
            preview: Some("Hello from user".to_string()),
            title: None,
            cwd: Some(Path::new(".").to_path_buf()),
            git_branch: None,
            git_sha: None,
            git_origin_url: None,
            source: Some(SessionSource::VSCode),
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
                thread_status: None,
            model_provider: Some(TEST_PROVIDER.to_string()),
            cli_version: Some("test_version".to_string()),
            created_at: Some(ts.into()),
            updated_at: page.items[0].updated_at.clone(),
        }],
        next_cursor: None,
        num_scanned_files: 1,
        reached_scan_cap: false,
    };
    assert_eq!(page, expected_page);

    // Entire file contents equality
    let meta = serde_json::json!({
        "timestamp": ts,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "base_instructions": null,
            "source": "vscode",
            "model_provider": "test-provider",
        }
    });
    let user_event = serde_json::json!({
        "timestamp": ts,
        "type": "event_msg",
        "payload": {"type": "user_message", "message": "Hello from user", "kind": "plain"}
    });
    let rec0 = serde_json::json!({"record_type": "response", "index": 0});
    let rec1 = serde_json::json!({"record_type": "response", "index": 1});
    let expected_content = format!("{meta}\n{user_event}\n{rec0}\n{rec1}\n");
    assert_eq!(content, expected_content);
}

#[tokio::test]
async fn test_base_instructions_missing_in_meta_defaults_to_null() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let ts = "2025-04-02T10-30-00";
    let uuid = Uuid::from_u128(101);
    let payload = serde_json::json!({
        "id": uuid,
        "timestamp": ts,
        "cwd": ".",
        "originator": "test_originator",
        "cli_version": "test_version",
        "source": "vscode",
        "model_provider": "test-provider",
    });
    write_session_file_with_meta_payload(home, ts, uuid, payload).unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    let head = read_head_for_summary(&page.items[0].path)
        .await
        .expect("session meta head");
    let first = head.first().expect("first head entry");
    assert_eq!(
        first.get("base_instructions"),
        Some(&serde_json::Value::Null)
    );
}

#[tokio::test]
async fn test_base_instructions_present_in_meta_is_preserved() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let ts = "2025-04-03T10-30-00";
    let uuid = Uuid::from_u128(102);
    let base_text = "Custom base instructions";
    let payload = serde_json::json!({
        "id": uuid,
        "timestamp": ts,
        "cwd": ".",
        "originator": "test_originator",
        "cli_version": "test_version",
        "source": "vscode",
        "model_provider": "test-provider",
        "base_instructions": {"text": base_text},
    });
    write_session_file_with_meta_payload(home, ts, uuid, payload).unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    let head = read_head_for_summary(&page.items[0].path)
        .await
        .expect("session meta head");
    let first = head.first().expect("first head entry");
    let base = first
        .get("base_instructions")
        .and_then(|value| value.get("text"))
        .and_then(serde_json::Value::as_str);
    assert_eq!(base, Some(base_text));
}

#[tokio::test]
async fn test_created_at_sort_uses_file_mtime_for_updated_at() -> Result<()> {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let ts = "2025-06-01T08-00-00";
    let uuid = Uuid::from_u128(43);
    write_session_file(
        home,
        ts,
        uuid,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let created = PrimitiveDateTime::parse(
        ts,
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]"),
    )?
    .assume_utc();
    let updated = created + Duration::hours(2);
    let expected_updated = updated.format(&time::format_description::well_known::Rfc3339)?;

    let file_path = home
        .join("sessions")
        .join("2025")
        .join("06")
        .join("01")
        .join(format!("rollout-{ts}-{uuid}.jsonl"));
    let file = std::fs::OpenOptions::new().write(true).open(&file_path)?;
    let times = FileTimes::new().set_modified(updated.into());
    file.set_times(times)?;

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await?;

    let item = page.items.first().expect("conversation item");
    assert_eq!(item.created_at.as_deref(), Some(ts));
    assert_eq!(item.updated_at.as_deref(), Some(expected_updated.as_str()));

    Ok(())
}

#[tokio::test]
async fn test_updated_at_uses_file_mtime() -> Result<()> {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let ts = "2025-06-01T08-00-00";
    let uuid = Uuid::from_u128(42);
    let day_dir = home.join("sessions").join("2025").join("06").join("01");
    fs::create_dir_all(&day_dir)?;
    let file_path = day_dir.join(format!("rollout-{ts}-{uuid}.jsonl"));
    let mut file = File::create(&file_path)?;

    let conversation_id = ThreadId::from_string(&uuid.to_string())?;
    let meta_line = RolloutLine {
        timestamp: ts.to_string(),
        item: RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: conversation_id,
                forked_from_id: None,
                timestamp: ts.to_string(),
                cwd: ".".into(),
                originator: "test_originator".into(),
                cli_version: "test_version".into(),
                source: SessionSource::VSCode,
                thread_source: None,
                root_thread_mode: None,
                        agent_nickname: None,
                agent_role: None,
                model_provider: Some("test-provider".into()),
                base_instructions: None,
                dynamic_tools: None,
                memory_mode: None,
                subscriptions: None,
            },
            git: None,
        }),
    };
    writeln!(file, "{}", serde_json::to_string(&meta_line)?)?;

    let user_event_line = RolloutLine {
        timestamp: ts.to_string(),
        item: RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "hello".into(),
            images: None,
            text_elements: Vec::new(),
            local_images: Vec::new(),
            skills: Vec::new(),
        })),
    };
    writeln!(file, "{}", serde_json::to_string(&user_event_line)?)?;

    let total_messages = 12usize;
    for idx in 0..total_messages {
        let response_line = RolloutLine {
            timestamp: format!("{ts}-{idx:02}"),
            item: RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".into(),
                content: vec![ContentItem::OutputText {
                    text: format!("reply-{idx}"),
                }],
                phase: None,
            }),
        };
        writeln!(file, "{}", serde_json::to_string(&response_line)?)?;
    }
    drop(file);

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        /*page_size*/ 1,
        /*cursor*/ None,
        ThreadSortKey::UpdatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await?;
    let item = page.items.first().expect("conversation item");
    assert_eq!(item.created_at.as_deref(), Some(ts));
    let updated = item
        .updated_at
        .as_deref()
        .and_then(|s| chrono::DateTime::parse_from_rfc3339(s).ok())
        .map(|dt| dt.with_timezone(&chrono::Utc))
        .expect("updated_at set from file mtime");
    let now = chrono::Utc::now();
    let age = now - updated;
    assert!(age.num_seconds().abs() < 30);

    Ok(())
}

#[tokio::test]
async fn test_cursor_paginates_same_second_filesystem_ties() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let ts = "2025-07-01T00-00-00";
    let u1 = Uuid::from_u128(1);
    let u2 = Uuid::from_u128(2);
    let u3 = Uuid::from_u128(3);

    write_session_file(
        home,
        ts,
        u1,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        ts,
        u2,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    write_session_file(
        home,
        ts,
        u3,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page1 = get_threads(
        home,
        /*page_size*/ 2,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    let p3 = home
        .join("sessions")
        .join("2025")
        .join("07")
        .join("01")
        .join(format!("rollout-2025-07-01T00-00-00-{u3}.jsonl"));
    let p2 = home
        .join("sessions")
        .join("2025")
        .join("07")
        .join("01")
        .join(format!("rollout-2025-07-01T00-00-00-{u2}.jsonl"));
    let updated_page1: Vec<Option<String>> =
        page1.items.iter().map(|i| i.updated_at.clone()).collect();
    let expected_cursor1: Cursor =
        serde_json::from_str(&format!("\"2025-07-01T00:00:00Z|{u2}\"")).unwrap();
    let expected_page1 = ThreadsPage {
        items: vec![
            ThreadItem {
                path: p3,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u3)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some(ts.to_string()),
                updated_at: updated_page1.first().cloned().flatten(),
            },
            ThreadItem {
                path: p2,
                agent_path: None,
                thread_id: Some(thread_id_from_uuid(u2)),
                forked_from_id: None,
                first_user_message: Some("Hello from user".to_string()),
                preview: Some("Hello from user".to_string()),
                title: None,
                cwd: Some(Path::new(".").to_path_buf()),
                git_branch: None,
                git_sha: None,
                git_origin_url: None,
                source: Some(SessionSource::VSCode),
                thread_source: None,
                root_thread_mode: None,
                system_thread: None,
                agent_nickname: None,
                agent_role: None,
                        thread_status: None,
                model_provider: Some(TEST_PROVIDER.to_string()),
                cli_version: Some("test_version".to_string()),
                created_at: Some(ts.to_string()),
                updated_at: updated_page1.get(1).cloned().flatten(),
            },
        ],
        next_cursor: Some(expected_cursor1.clone()),
        num_scanned_files: 3,
        reached_scan_cap: false,
    };
    assert_eq!(page1, expected_page1);

    let page2 = get_threads(
        home,
        /*page_size*/ 2,
        page1.next_cursor.as_ref(),
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let p1 = home
        .join("sessions")
        .join("2025")
        .join("07")
        .join("01")
        .join(format!("rollout-2025-07-01T00-00-00-{u1}.jsonl"));
    let updated_page2: Vec<Option<String>> =
        page2.items.iter().map(|i| i.updated_at.clone()).collect();
    let expected_page2 = ThreadsPage {
        items: vec![ThreadItem {
            path: p1,
            agent_path: None,
            thread_id: Some(thread_id_from_uuid(u1)),
            forked_from_id: None,
            first_user_message: Some("Hello from user".to_string()),
            preview: Some("Hello from user".to_string()),
            title: None,
            cwd: Some(Path::new(".").to_path_buf()),
            git_branch: None,
            git_sha: None,
            git_origin_url: None,
            source: Some(SessionSource::VSCode),
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
                thread_status: None,
            model_provider: Some(TEST_PROVIDER.to_string()),
            cli_version: Some("test_version".to_string()),
            created_at: Some(ts.to_string()),
            updated_at: updated_page2.first().cloned().flatten(),
        }],
        next_cursor: None,
        num_scanned_files: 3,
        reached_scan_cap: false,
    };
    assert_eq!(page2, expected_page2);
}

#[tokio::test]
async fn test_source_filter_excludes_non_matching_sessions() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let interactive_id = Uuid::from_u128(42);
    let non_interactive_id = Uuid::from_u128(77);

    write_session_file(
        home,
        "2025-08-02T10-00-00",
        interactive_id,
        /*num_records*/ 2,
        Some(SessionSource::Cli),
    )
    .unwrap();
    write_session_file(
        home,
        "2025-08-01T10-00-00",
        non_interactive_id,
        /*num_records*/ 2,
        Some(SessionSource::Exec),
    )
    .unwrap();

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let interactive_only = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let paths: Vec<_> = interactive_only
        .items
        .iter()
        .map(|item| item.path.as_path())
        .collect();

    assert_eq!(paths.len(), 1);
    assert!(paths.iter().all(|path| {
        path.ends_with("rollout-2025-08-02T10-00-00-00000000-0000-0000-0000-00000000002a.jsonl")
    }));

    let all_sessions = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    let all_paths: Vec<_> = all_sessions
        .items
        .into_iter()
        .map(|item| item.path)
        .collect();
    assert_eq!(all_paths.len(), 2);
    assert!(all_paths.iter().any(|path| {
        path.ends_with("rollout-2025-08-02T10-00-00-00000000-0000-0000-0000-00000000002a.jsonl")
    }));
    assert!(all_paths.iter().any(|path| {
        path.ends_with("rollout-2025-08-01T10-00-00-00000000-0000-0000-0000-00000000004d.jsonl")
    }));
}

#[tokio::test]
async fn test_model_provider_filter_selects_only_matching_sessions() -> Result<()> {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let openai_id = Uuid::from_u128(1);
    let beta_id = Uuid::from_u128(2);
    let none_id = Uuid::from_u128(3);

    write_session_file_with_provider(
        home,
        "2025-09-01T12-00-00",
        openai_id,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
        Some("openai"),
    )?;
    write_session_file_with_provider(
        home,
        "2025-09-01T11-00-00",
        beta_id,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
        Some("beta"),
    )?;
    write_session_file_with_provider(
        home,
        "2025-09-01T10-00-00",
        none_id,
        /*num_records*/ 1,
        Some(SessionSource::VSCode),
        /*model_provider*/ None,
    )?;

    let openai_id_str = openai_id.to_string();
    let none_id_str = none_id.to_string();
    let openai_filter = provider_vec(&["openai"]);
    let openai_sessions = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        Some(openai_filter.as_slice()),
        /*cwd_filters*/ None,
        "openai",
    )
    .await?;
    assert_eq!(openai_sessions.items.len(), 2);
    let openai_ids: Vec<_> = openai_sessions
        .items
        .iter()
        .filter_map(|item| item.thread_id.as_ref().map(ToString::to_string))
        .collect();
    assert!(openai_ids.contains(&openai_id_str));
    assert!(openai_ids.contains(&none_id_str));

    let beta_filter = provider_vec(&["beta"]);
    let beta_sessions = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        Some(beta_filter.as_slice()),
        /*cwd_filters*/ None,
        "openai",
    )
    .await?;
    assert_eq!(beta_sessions.items.len(), 1);
    let beta_id_str = beta_id.to_string();
    let beta_head = beta_sessions
        .items
        .first()
        .and_then(|item| item.thread_id.as_ref().map(ToString::to_string));
    assert_eq!(beta_head.as_deref(), Some(beta_id_str.as_str()));

    let unknown_filter = provider_vec(&["unknown"]);
    let unknown_sessions = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        Some(unknown_filter.as_slice()),
        /*cwd_filters*/ None,
        "openai",
    )
    .await?;
    assert!(unknown_sessions.items.is_empty());

    let all_sessions = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        "openai",
    )
    .await?;
    assert_eq!(all_sessions.items.len(), 3);

    Ok(())
}

/// Writes a rollout in the flat layout
/// (`sessions/rollout-<uuid>__<role>__<path>/rollout.jsonl`).
fn write_flat_session_file(
    root: &Path,
    ts_str: &str,
    uuid: Uuid,
    role: Option<&str>,
    agent_path: Option<&str>,
) -> std::io::Result<(PathBuf, std::time::SystemTime)> {
    let format: &[FormatItem] =
        format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
    let dt = PrimitiveDateTime::parse(ts_str, format)
        .unwrap()
        .assume_utc();
    let mut name = format!("rollout-{uuid}");
    if let Some(role) = role {
        name.push_str("__");
        name.push_str(role);
    }
    if let Some(agent_path) = agent_path {
        name.push_str("__");
        name.push_str(agent_path);
    }
    let container = root.join("sessions").join(name);
    fs::create_dir_all(&container)?;
    let path = container.join("rollout.jsonl");
    let mut file = File::create(&path)?;
    let meta = serde_json::json!({
        "timestamp": ts_str,
        "type": "session_meta",
        "payload": {
            "id": uuid,
            "timestamp": ts_str,
            "cwd": ".",
            "originator": "test_originator",
            "cli_version": "test_version",
            "source": "vscode",
            "model_provider": "test-provider",
        },
    });
    writeln!(file, "{meta}")?;
    let user_event = serde_json::json!({
        "timestamp": ts_str,
        "type": "event_msg",
        "payload": {"type": "user_message", "message": "Hello from user", "kind": "plain"}
    });
    writeln!(file, "{user_event}")?;
    let modified = std::time::SystemTime::from(dt);
    let times = FileTimes::new().set_modified(modified);
    file.set_times(times)?;
    Ok((path, modified))
}

#[test]
fn rollout_name_parser_accepts_flat_and_legacy_names() {
    let uuid = Uuid::from_u128(0x1234_5678_9abc_def0_1234_5678_9abc_def0);
    // New format: uuid directly after the prefix, suffix ignored.
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!(
            "rollout-{uuid}__project-pm__self-owner_dev"
        )),
        Some(uuid)
    );
    // Bare new format with no suffix.
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!("rollout-{uuid}")),
        Some(uuid)
    );
    // Legacy timestamp form, both file and container names.
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!(
            "rollout-2025-01-03T12-00-00-{uuid}.jsonl"
        )),
        Some(uuid)
    );
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!("rollout-2025-01-03T12-00-00-{uuid}")),
        Some(uuid)
    );
    // Compact suffix on a new-format file name.
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!(
            "rollout-{uuid}__role.compact-000001.jsonl"
        )),
        Some(uuid)
    );
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name("rollout-not-a-uuid"),
        None
    );
}

#[test]
fn session_container_name_sanitizes_and_omits_empty_segments() {
    let uuid = Uuid::from_u128(7);
    let id = thread_id_from_uuid(uuid);
    assert_eq!(
        crate::layout::session_container_name(id, Some("project pm"), Some("/self/owner dev_2")),
        format!("rollout-{uuid}__project-pm__self-owner-dev_2")
    );
    assert_eq!(
        crate::layout::session_container_name(id, Some("///"), Some("  ")),
        format!("rollout-{uuid}")
    );
    assert_eq!(
        crate::layout::session_container_name(id, None, Some("/self/owner")),
        format!("rollout-{uuid}__self-owner")
    );
    assert_eq!(
        crate::layout::session_container_name(id, Some("reviewer"), None),
        format!("rollout-{uuid}__reviewer")
    );
    // Non-ASCII and punctuation collapse to single dashes, and segments are
    // truncated without leaving a trailing dash.
    assert_eq!(
        crate::layout::session_container_name(id, Some("评审员"), None),
        format!("rollout-{uuid}")
    );
    assert_eq!(
        crate::layout::session_container_name(id, Some("a  b---c"), Some("x//y")),
        format!("rollout-{uuid}__a-b-c__x-y")
    );
    let long_role = "r".repeat(60);
    let long_path = "p".repeat(120);
    assert_eq!(
        crate::layout::session_container_name(id, Some(&long_role), Some(&long_path)),
        format!("rollout-{uuid}__{}__{}", "r".repeat(40), "p".repeat(80))
    );
    // Only the uuid directly after the prefix is used, even if a suffix looks
    // like another uuid.
    let other = Uuid::from_u128(9);
    assert_eq!(
        crate::layout::parse_uuid_from_rollout_name(&format!("rollout-{uuid}__{other}")),
        Some(uuid)
    );
}

#[tokio::test]
async fn test_list_threads_merges_flat_and_legacy_layouts_by_mtime() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let legacy_uuid = Uuid::from_u128(11);
    write_session_file(
        home,
        "2025-08-01T10-00-00",
        legacy_uuid,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let flat_uuid = Uuid::from_u128(12);
    let (flat_path, _) = write_flat_session_file(
        home,
        "2025-08-02T10-00-00",
        flat_uuid,
        Some("project-pm"),
        Some("self-owner"),
    )
    .unwrap();

    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    let ids: Vec<Option<ThreadId>> = page.items.iter().map(|item| item.thread_id).collect();
    assert_eq!(
        ids,
        vec![
            Some(thread_id_from_uuid(flat_uuid)),
            Some(thread_id_from_uuid(legacy_uuid))
        ]
    );
    assert_eq!(page.items[0].path, flat_path);
    assert_eq!(
        page.items[0].created_at.as_deref(),
        Some("2025-08-02T10-00-00")
    );
}

#[tokio::test]
async fn test_list_threads_dedups_same_id_across_layouts_keeping_newest_mtime() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let uuid = Uuid::from_u128(13);
    let thread_id = thread_id_from_uuid(uuid);
    // Same thread id written to both layouts: legacy copy is older, flat copy
    // newer. Listing must return one entry, sourced from the flat copy.
    write_session_file(
        home,
        "2025-08-03T10-00-00",
        uuid,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    let (flat_path, flat_modified) = write_flat_session_file(
        home,
        "2025-08-03T10-00-00",
        uuid,
        Some("project-pm"),
        Some("self-owner"),
    )
    .unwrap();
    let legacy_path = home
        .join("sessions/2025/08/03")
        .join(format!("rollout-2025-08-03T10-00-00-{uuid}.jsonl"));
    let legacy_older = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&legacy_path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(legacy_older))
        .unwrap();

    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::UpdatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(page.items.len(), 1, "same id must not be listed twice");
    assert_eq!(page.items[0].thread_id, Some(thread_id));
    assert_eq!(page.items[0].path, flat_path);
    let expected_updated = time::OffsetDateTime::from(flat_modified);
    let expected_updated = expected_updated
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    assert_eq!(page.items[0].updated_at.as_deref(), Some(expected_updated.as_str()));
}

#[tokio::test]
async fn test_list_threads_paginates_across_flat_and_legacy_layouts() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    let newest_flat = Uuid::from_u128(31);
    write_flat_session_file(home, "2025-10-04T00-00-00", newest_flat, Some("pm"), None).unwrap();
    let middle_legacy = Uuid::from_u128(32);
    write_session_file(
        home,
        "2025-10-03T00-00-00",
        middle_legacy,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    let oldest_flat = Uuid::from_u128(33);
    write_flat_session_file(home, "2025-10-02T00-00-00", oldest_flat, None, None).unwrap();

    let page1 = get_threads(
        home,
        /*page_size*/ 2,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    assert_eq!(
        page1
            .items
            .iter()
            .filter_map(|item| item.thread_id)
            .collect::<Vec<_>>(),
        vec![
            thread_id_from_uuid(newest_flat),
            thread_id_from_uuid(middle_legacy)
        ]
    );
    let cursor = page1.next_cursor.clone().expect("cursor");

    let page2 = get_threads(
        home,
        /*page_size*/ 2,
        Some(&cursor),
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    assert_eq!(
        page2
            .items
            .iter()
            .filter_map(|item| item.thread_id)
            .collect::<Vec<_>>(),
        vec![thread_id_from_uuid(oldest_flat)]
    );
    assert!(page2.next_cursor.is_none());
}

#[tokio::test]
async fn test_list_threads_sorts_by_head_mtime_not_session_meta() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();

    // The file with the *older* session_meta timestamp is touched later, so it
    // must sort first.
    let old_meta_new_mtime = Uuid::from_u128(21);
    write_session_file(
        home,
        "2025-09-01T00-00-00",
        old_meta_new_mtime,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();
    let newer_meta = Uuid::from_u128(22);
    write_session_file(
        home,
        "2025-09-02T00-00-00",
        newer_meta,
        /*num_records*/ 0,
        Some(SessionSource::VSCode),
    )
    .unwrap();

    let old_meta_path = home.join("sessions/2025/09/01").join(format!(
        "rollout-2025-09-01T00-00-00-{old_meta_new_mtime}.jsonl"
    ));
    let newer_meta_path = home
        .join("sessions/2025/09/02")
        .join(format!("rollout-2025-09-02T00-00-00-{newer_meta}.jsonl"));
    let earlier = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000);
    let later = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(2_000_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(&old_meta_path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(later))
        .unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(&newer_meta_path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(earlier))
        .unwrap();

    let page = get_threads(
        home,
        /*page_size*/ 10,
        /*cursor*/ None,
        ThreadSortKey::CreatedAt,
        NO_SOURCE_FILTER,
        /*model_providers*/ None,
        /*cwd_filters*/ None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();

    assert_eq!(
        page.items.first().and_then(|item| item.thread_id),
        Some(thread_id_from_uuid(old_meta_new_mtime))
    );
}

/// Builds a rollout whose head window holds large, summary-irrelevant lines.
///
/// The `session_meta` envelope's top-level key order is hand-written, and `extra_lines` are raw
/// JSONL strings, because re-serializing a `serde_json::Value` would sort the keys and defeat the
/// fast-path prefix check. Only `meta_payload`'s internal key order comes from `serde_json`.
fn write_head_summary_fixture(
    path: &Path,
    meta_payload: serde_json::Value,
    extra_lines: &[String],
) {
    let mut file = File::create(path).unwrap();
    writeln!(
        file,
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"session_meta","payload":{meta_payload}}}"#
    )
    .unwrap();
    for line in extra_lines {
        writeln!(file, "{line}").unwrap();
    }
}

fn big_turn_context(turn_id: &str, padding: usize) -> String {
    format!(
        r#"{{"timestamp":"2025-01-03T12:00:01Z","type":"turn_context","payload":{{"turn_id":"{turn_id}","cwd":"/tmp","model":"{}"}}}}"#,
        "m".repeat(padding)
    )
}

fn user_message_event(message: &str) -> String {
    format!(
        r#"{{"timestamp":"2025-01-03T12:00:02Z","type":"event_msg","payload":{{"type":"user_message","message":"{message}"}}}}"#
    )
}

fn response_item_message(timestamp: &str, role: &str, text: &str) -> String {
    format!(
        r#"{{"timestamp":"{timestamp}","type":"response_item","payload":{{"type":"message","role":"{role}","content":[{{"type":"input_text","text":"{text}"}}]}}}}"#
    )
}

fn compacted_line(timestamp: &str) -> String {
    format!(r#"{{"timestamp":"{timestamp}","type":"compacted","payload":{{"message":"summary"}}}}"#)
}

/// A canonical `turn_context` envelope around an arbitrary payload.
///
/// The payload is serialized with `serde_json` so its strings are escaped correctly; only the
/// top-level key order is hand-written, which is what the fast-path prefix check looks at.
fn turn_context_with_payload(payload: serde_json::Value) -> String {
    format!(r#"{{"timestamp":"2025-01-03T12:00:01Z","type":"turn_context","payload":{payload}}}"#)
}

/// A `turn_context` whose payload string holds braces, a quote and a backslash escape.
fn turn_context_with_braces(turn_id: &str) -> String {
    turn_context_with_payload(serde_json::json!({
        "turn_id": turn_id,
        "note": "a } b { c \" d \\ e",
    }))
}

fn summary_meta(uuid: Uuid) -> serde_json::Value {
    serde_json::json!({
        "id": uuid,
        "timestamp": "2025-01-03T12:00:00Z",
        "cwd": "/tmp/project",
        "originator": "test",
        "cli_version": "9.9.9",
        "source": "vscode",
        "model_provider": TEST_PROVIDER,
        "forked_from_id": Uuid::from_u128(999),
        "git": {
            "commit_hash": "abc123",
            "branch": "main",
            "repository_url": "https://example.com/repo"
        },
    })
}

/// The preview probe must be an exact superset test for the full head scan:
/// whenever the probe reports "no preview", the scan must yield an empty
/// preview and first-user-message, and whenever it reports "maybe", the scan
/// must be allowed to produce one. This drives both over a corpus that covers
/// whitespace, field order, deep placement, and the byte/line caps.
#[tokio::test]
async fn preview_probe_never_under_reports_a_scannable_preview() {
    let cases: Vec<(&str, Vec<String>)> = vec![
        ("empty", Vec::new()),
        ("legacy compact", vec![user_message_event("compact message")]),
        (
            "legacy spaced envelope",
            vec![r#"{ "timestamp": "2025-01-03T12:00:01Z", "payload": { "message": "spaced", "kind": "plain", "type": "user_message" }, "type": "event_msg" }"#.to_string()],
        ),
        (
            "goal updated",
            vec![r#"{"timestamp":"2025-01-03T12:00:01Z","type":"event_msg","payload":{"type":"thread_goal_updated","goal":{"goal_id":"g","objective":"ship it","status":"active","tokens_used":1,"time_used_seconds":2,"created_at":"2025-01-03T12:00:01Z","updated_at":"2025-01-03T12:00:01Z"}}}"#.to_string()],
        ),
        (
            "preview deep in window",
            {
                let mut lines: Vec<String> = (0..150).map(|i| big_turn_context(&format!("t{i}"), 100)).collect();
                lines.push(user_message_event("deep message"));
                lines
            },
        ),
        (
            "modern only (response_item user)",
            vec![response_item_message("2025-01-03T12:00:09Z", "user", "modern")],
        ),
        (
            "huge pad then preview",
            {
                let mut lines = vec![big_turn_context("huge", 400_000)];
                lines.push(user_message_event("after huge"));
                lines
            },
        ),
    ];

    for (name, lines) in cases {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("rollout.jsonl");
        write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(940)), &lines);

        let probe = crate::list::head_window_may_contain_preview(&path)
            .await
            .unwrap_or_else(|error| panic!("{name}: probe error {error}"));
        let summary = crate::list::read_head_summary(&path)
            .await
            .unwrap_or_else(|error| panic!("{name}: scan error {error}"));
        let scan_has_preview =
            summary.preview_for_test().is_some() || summary.first_user_message_for_test().is_some();

        if scan_has_preview {
            assert!(
                probe,
                "{name}: scan produced a preview but the probe reported none (would drop it)"
            );
        }
    }
}

/// A preview that sits beyond the head window is legitimately absent from the
/// scan, so the probe may report "no preview" there without diverging: both the
/// probe and the scan agree there is nothing to find inside the window.
#[tokio::test]
async fn preview_probe_and_scan_agree_beyond_the_window() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let mut lines: Vec<String> = (0..215)
        .map(|i| big_turn_context(&format!("t{i}"), 50))
        .collect();
    lines.push(user_message_event("too late"));
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(941)), &lines);

    let probe = crate::list::head_window_may_contain_preview(&path)
        .await
        .expect("probe");
    let summary = crate::list::read_head_summary(&path).await.expect("scan");
    assert_eq!(
        summary.first_user_message_for_test(),
        None,
        "a preview beyond the window is not scanned"
    );
    assert!(
        !probe,
        "the probe must also not report a marker outside the window"
    );
}

/// A first line that merely *looks* like a timestamp envelope but is not
/// `session_meta` must not make the probe start the post-meta byte budget
/// early. If it did, a large following line would be truncated at the 6MB cap
/// and the probe could stop before a real preview that the scan still reaches —
/// the silent "drop a preview" direction. Both the probe and the scan must see
/// the preview that sits after a large non-meta first line.
#[tokio::test]
async fn preview_probe_does_not_trust_a_timestamp_prefix_for_session_meta() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // First line: starts with `{"timestamp"` but is a `turn_context`, not meta.
    let fake_meta_prefix =
        r#"{"timestamp":"2025-01-03T12:00:00Z","type":"turn_context","payload":{"cwd":"/tmp"}}"#
            .to_string();
    // Then a >6MB non-meta line, then the real session_meta and a preview.
    // If the probe wrongly counted the fake line as meta, the 6MB budget would
    // be consumed by the big line and the real meta + preview would be cut off.
    let big = big_turn_context("big", 7 * 1024 * 1024);
    let real_meta = format!(
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"session_meta","payload":{}}}"#,
        summary_meta(Uuid::from_u128(942))
    );
    let body = format!(
        "{fake_meta_prefix}\n{big}\n{real_meta}\n{}\n",
        user_message_event("preview after fake prefix")
    );
    std::fs::write(&path, body).unwrap();

    let probe = crate::list::head_window_may_contain_preview(&path)
        .await
        .expect("probe");
    assert!(
        probe,
        "the probe must keep reading past a non-meta timestamp-prefixed line and find the preview"
    );
}

#[tokio::test]
async fn head_summary_skips_large_irrelevant_lines_without_changing_facts() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(701);
    let path = temp.path().join("rollout.jsonl");
    let mut lines = Vec::new();
    for index in 0..40 {
        lines.push(big_turn_context(&format!("turn-{index}"), 20_000));
    }
    lines.push(user_message_event("Hello from user"));
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    let item = read_thread_item_from_rollout(path.clone())
        .await
        .expect("head summary");
    assert_eq!(item.thread_id, Some(thread_id_from_uuid(uuid)));
    assert_eq!(
        item.forked_from_id,
        Some(thread_id_from_uuid(Uuid::from_u128(999)))
    );
    assert_eq!(item.first_user_message.as_deref(), Some("Hello from user"));
    assert_eq!(item.preview.as_deref(), Some("Hello from user"));
    assert_eq!(item.cwd.as_deref(), Some(Path::new("/tmp/project")));
    assert_eq!(item.source, Some(SessionSource::VSCode));
    assert_eq!(item.model_provider.as_deref(), Some(TEST_PROVIDER));
    assert_eq!(item.cli_version.as_deref(), Some("9.9.9"));
    assert_eq!(item.git_branch.as_deref(), Some("main"));
    assert_eq!(item.git_sha.as_deref(), Some("abc123"));
    assert_eq!(
        item.git_origin_url.as_deref(),
        Some("https://example.com/repo")
    );
}

#[tokio::test]
async fn head_summary_keeps_absent_first_user_message_and_scan_window() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(702);
    let path = temp.path().join("rollout.jsonl");
    let mut lines = Vec::new();
    for index in 0..250 {
        lines.push(big_turn_context(&format!("turn-{index}"), 500));
    }
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    let item = read_thread_item_from_rollout(path)
        .await
        .expect("head summary");
    assert_eq!(item.first_user_message, None);
    assert_eq!(item.preview, None);
    // The scan window must stay `HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT` non-empty lines.
    assert_eq!(item.created_at.as_deref(), Some("2025-01-03T12:00:00Z"));
}

#[tokio::test]
async fn head_summary_handles_oversized_single_line() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(703);
    let path = temp.path().join("rollout.jsonl");
    let lines = vec![
        big_turn_context("huge", 4 * 1024 * 1024),
        user_message_event("after huge line"),
    ];
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    let item = read_thread_item_from_rollout(path)
        .await
        .expect("head summary");
    assert_eq!(item.first_user_message.as_deref(), Some("after huge line"));
    assert_eq!(item.preview.as_deref(), Some("after huge line"));
}

#[tokio::test]
async fn head_summary_of_empty_file_has_no_thread_item() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    fs::write(&path, "").unwrap();

    assert!(read_thread_item_from_rollout(path).await.is_none());
}

#[tokio::test]
async fn head_summary_keeps_non_canonical_lines_on_the_typed_path() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(704);
    let path = temp.path().join("rollout.jsonl");
    let mut file = File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": summary_meta(uuid),
        })
    )
    .unwrap();
    // Whitespace-heavy envelope with a duplicate `payload` key: must not be skipped.
    writeln!(
        file,
        r#"{{ "timestamp": "2025-01-03T12:00:01Z", "type": "turn_context", "payload": {{}}, "payload": {{"turn_id": "x"}} }}"#
    )
    .unwrap();
    writeln!(file, "{}", user_message_event("still found")).unwrap();

    let item = read_thread_item_from_rollout(path)
        .await
        .expect("head summary");
    assert_eq!(item.first_user_message.as_deref(), Some("still found"));
}

#[tokio::test]
async fn head_summary_matches_reference_reader_field_by_field() {
    let cases: Vec<(&str, serde_json::Value, Vec<String>, usize)> = vec![
        (
            "user message present",
            summary_meta(Uuid::from_u128(801)),
            vec![
                big_turn_context("t1", 50_000),
                user_message_event("first message"),
                user_message_event("second message"),
            ],
            1,
        ),
        (
            "no user message",
            summary_meta(Uuid::from_u128(802)),
            vec![big_turn_context("t1", 1_000); 220],
            // The scan window stops at `HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT` lines; the
            // session meta line is decoded, so the remaining 209 are skipped as opaque.
            209,
        ),
        (
            "user message beyond the scan window",
            summary_meta(Uuid::from_u128(803)),
            {
                let mut lines = vec![big_turn_context("t1", 200); 215];
                lines.push(user_message_event("too late"));
                lines
            },
            209,
        ),
        (
            "only the session meta line",
            summary_meta(Uuid::from_u128(804)),
            Vec::new(),
            0,
        ),
        (
            "response item after session meta keeps the meta timestamp",
            summary_meta(Uuid::from_u128(805)),
            vec![
                response_item_message("2025-01-03T12:00:09Z", "assistant", "done"),
                big_turn_context("t1", 1_000),
            ],
            2,
        ),
        (
            "compacted line is skipped like the typed path",
            summary_meta(Uuid::from_u128(807)),
            vec![
                compacted_line("2025-01-03T12:00:05Z"),
                big_turn_context("t1", 1_000),
            ],
            2,
        ),
        (
            "payload string with braces stays ignorable",
            summary_meta(Uuid::from_u128(808)),
            vec![turn_context_with_braces("t1"), big_turn_context("t2", 500)],
            2,
        ),
    ];

    for (name, meta, lines, expected_opaque) in cases {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("rollout.jsonl");
        write_head_summary_fixture(&path, meta, &lines);

        let opaque = crate::list::assert_head_summary_matches_reference(&path)
            .await
            .unwrap_or_else(|error| panic!("{name}: {error}"));
        assert_eq!(opaque, expected_opaque, "{name}");
    }
}

#[tokio::test]
async fn read_head_for_summary_matches_reference_projection() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(809);
    let path = temp.path().join("rollout.jsonl");
    let lines = vec![
        turn_context_with_braces("t1"),
        response_item_message("2025-01-03T12:00:09Z", "assistant", "done"),
        compacted_line("2025-01-03T12:00:05Z"),
        user_message_event("event msg is dropped"),
        response_item_message("2025-01-03T12:00:10Z", "user", "second"),
    ];
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    let optimized = read_head_for_summary(&path).await.expect("optimized head");
    let reference = crate::list::reference_head_for_summary_for_tests(&path)
        .await
        .expect("reference head");
    assert_eq!(optimized, reference);
    // The projection keeps only `session_meta` and `response_item` lines.
    assert_eq!(optimized.len(), 3);
}

#[tokio::test]
async fn head_summary_keeps_trailing_top_level_key_on_the_typed_path() {
    let temp = TempDir::new().unwrap();
    let uuid = Uuid::from_u128(811);
    let path = temp.path().join("rollout.jsonl");
    let lines = vec![
        // Looks canonical but has a top-level key after `payload`, so the fast path must decline.
        r#"{"timestamp":"2025-01-03T12:00:01Z","type":"turn_context","payload":{"turn_id":"t1"},"extra":1}"#.to_string(),
        // And the same for the projection reader.
        r#"{"timestamp":"2025-01-03T12:00:02Z","type":"compacted","payload":{"message":"m"},"extra":1}"#.to_string(),
        user_message_event("still found"),
    ];
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    // Neither line is skippable, so neither counts as opaque.
    let opaque = crate::list::assert_head_summary_matches_reference(&path)
        .await
        .expect("head summary matches reference");
    assert_eq!(opaque, 0);

    let optimized = read_head_for_summary(&path).await.expect("optimized head");
    let reference = crate::list::reference_head_for_summary_for_tests(&path)
        .await
        .expect("reference head");
    assert_eq!(optimized, reference);
    assert_eq!(optimized.len(), 1);
}

#[tokio::test]
async fn head_summary_response_item_before_session_meta_sets_timestamp() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // No session meta yet, so `created_at` is unset and the response item must be decoded to
    // supply the timestamp fallback rather than being skipped.
    let mut file = File::create(&path).unwrap();
    writeln!(
        file,
        "{}",
        response_item_message("2025-01-03T12:00:09Z", "assistant", "before meta")
    )
    .unwrap();
    writeln!(file, "{}", user_message_event("hello")).unwrap();

    let opaque = crate::list::assert_head_summary_matches_reference(&path)
        .await
        .expect("head summary matches reference");
    // Without a session meta the response item must be decoded for the `created_at` fallback.
    assert_eq!(opaque, 0);
}

/// Summary-irrelevant `event_msg` lines must be skipped without changing facts.
///
/// `classify_head_line` cannot skip these: only the payload reveals the
/// discriminator. The `resume_head_line_is_inert` shortcut can, and this test
/// proves both halves — the skips happen (`skips > 0`), and every summary field
/// matches the force-typed-path run.
#[tokio::test]
async fn head_summary_skips_inert_event_msgs_and_matches_typed_path() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let inert = |kind: &str, padding: usize| {
        format!(
            r#"{{"timestamp":"2025-01-03T12:00:03Z","type":"event_msg","payload":{{"type":"{kind}","padding":"{}"}}}}"#,
            "p".repeat(padding)
        )
    };
    write_head_summary_fixture(
        &path,
        summary_meta(Uuid::from_u128(901)),
        &[
            inert("item_completed", 40_000),
            inert("token_count", 40_000),
            inert("exec_command_end", 40_000),
            user_message_event("the head message"),
            inert("turn_context", 0),
        ],
    );

    crate::list::take_head_summary_skips();
    let optimized = crate::list::read_head_summary_accumulator(&path)
        .await
        .expect("optimized head");
    let skips = crate::list::take_head_summary_skips();
    let optimized = optimized.into_summary();

    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path)
        .await
        .expect("typed head");
    crate::list::set_head_summary_skip_disabled(false);

    assert!(skips > 0, "the shortcut must actually be taken");
    assert_eq!(
        optimized, typed,
        "skipping inert lines must not change any summary field"
    );
}

/// A later `user_message` substring must force the typed path.
///
/// The guard is deliberately conservative: it declines any line that mentions a
/// preview discriminator anywhere, not just where a duplicate top-level key
/// would really change the typed result. This proves the conservative side is
/// live (a nested mention is enough to keep the line on the typed path), so the
/// shortcut can never trade the byte scan for a wrong skip.
#[tokio::test]
async fn head_summary_does_not_skip_lines_with_a_later_preview_discriminator() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // Inert first discriminator, then a `"type":"user_message"` later in the
    // same payload. The guard rejects the line purely on the byte search.
    let sneaky = r#"{"timestamp":"2025-01-03T12:00:04Z","type":"event_msg","payload":{"type":"token_count","note":"x","extra":{"type":"user_message","message":"hidden head message"}}}"#;
    write_head_summary_fixture(
        &path,
        summary_meta(Uuid::from_u128(902)),
        &[sneaky.to_string()],
    );

    crate::list::take_head_summary_skips();
    let optimized = crate::list::read_head_summary_accumulator(&path)
        .await
        .expect("optimized head");
    let skips = crate::list::take_head_summary_skips();
    let optimized = optimized.into_summary();
    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path)
        .await
        .expect("typed head");
    crate::list::set_head_summary_skip_disabled(false);

    assert_eq!(
        skips, 0,
        "a line carrying a preview discriminator must not be skipped"
    );
    assert_eq!(optimized, typed);
}

/// An unknown `event_msg` discriminator must keep the typed parser's behaviour.
#[tokio::test]
async fn head_summary_does_not_skip_unknown_event_discriminators() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let unknown = r#"{"timestamp":"2025-01-03T12:00:05Z","type":"event_msg","payload":{"type":"some_future_event","data":1}}"#;
    write_head_summary_fixture(
        &path,
        summary_meta(Uuid::from_u128(903)),
        &[unknown.to_string()],
    );

    crate::list::take_head_summary_skips();
    let optimized = crate::list::read_head_summary_accumulator(&path)
        .await
        .expect("optimized head");
    let skips = crate::list::take_head_summary_skips();
    let optimized = optimized.into_summary();
    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path)
        .await
        .expect("typed head");
    crate::list::set_head_summary_skip_disabled(false);

    assert_eq!(
        skips, 0,
        "an unknown discriminator must fall back to the typed parser"
    );
    assert_eq!(optimized, typed);
}

/// Non-canonical envelopes must keep the typed parser's behaviour.
#[tokio::test]
async fn head_summary_does_not_skip_non_canonical_envelopes() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let lines = vec![
        // Extra top-level key after `payload`.
        r#"{"timestamp":"2025-01-03T12:00:06Z","type":"event_msg","payload":{"type":"token_count"},"extra":1}"#.to_string(),
        // Pretty-printed (leading whitespace inside the object).
        r#"{ "timestamp":"2025-01-03T12:00:07Z","type":"event_msg","payload":{"type":"token_count"}}"#.to_string(),
    ];
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(904)), &lines);

    crate::list::take_head_summary_skips();
    let optimized = crate::list::read_head_summary_accumulator(&path)
        .await
        .expect("optimized head");
    let skips = crate::list::take_head_summary_skips();
    let optimized = optimized.into_summary();
    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path)
        .await
        .expect("typed head");
    crate::list::set_head_summary_skip_disabled(false);

    assert_eq!(skips, 0, "non-canonical envelopes must fall back");
    assert_eq!(optimized, typed);
}

/// CRLF endings and a final line with no newline must behave identically.
#[tokio::test]
async fn head_summary_skip_handles_crlf_and_missing_final_newline() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let meta = format!(
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"session_meta","payload":{}}}"#,
        summary_meta(Uuid::from_u128(905))
    );
    let inert = r#"{"timestamp":"2025-01-03T12:00:08Z","type":"event_msg","payload":{"type":"token_count","n":1}}"#;
    let user = user_message_event("crlf head message");
    // CRLF everywhere, and the last line has no trailing newline.
    let body = format!("{meta}\r\n{inert}\r\n{user}");
    std::fs::write(&path, body).unwrap();

    crate::list::take_head_summary_skips();
    let optimized = crate::list::read_head_summary_accumulator(&path)
        .await
        .expect("optimized head");
    let skips = crate::list::take_head_summary_skips();
    let optimized = optimized.into_summary();
    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path)
        .await
        .expect("typed head");
    crate::list::set_head_summary_skip_disabled(false);

    assert_eq!(
        optimized, typed,
        "CRLF and a missing final newline must not matter"
    );
    assert!(skips > 0, "the inert line must still be skipped");
}

/// Computing the envelope once must match computing it twice for every line shape.
///
/// The head scan used to run `canonical_head_envelope` separately inside
/// `classify_head_line` and `resume_head_line_is_inert`. This drives both the
/// new single-scan path and the old two-scan path over a corpus that covers
/// every branch (canonical turn_context/compacted/events, non-canonical shapes,
/// unknown discriminators, a later preview discriminator, CRLF, no trailing
/// newline) and asserts the resulting summaries are identical.
#[tokio::test]
async fn head_summary_single_envelope_scan_matches_double_scan() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let inert_event = |kind: &str, padding: usize| {
        format!(
            r#"{{"timestamp":"2025-01-03T12:00:03Z","type":"event_msg","payload":{{"type":"{kind}","padding":"{}"}}}}"#,
            "p".repeat(padding)
        )
    };
    // `wants_more()` stops once `session_meta`, a preview, and a first
    // `user_message` are all present, so the sole `user_message` line goes
    // last: every other shape below is then actually scanned on both paths.
    let lines = vec![
        // Canonical ignorable types.
        big_turn_context("t1", 20_000),
        compacted_line("2025-01-03T12:00:04Z"),
        // Canonical event_msg, inert and head-observable.
        inert_event("item_completed", 20_000),
        inert_event("token_count", 0),
        r#"{"timestamp":"2025-01-03T12:00:05Z","type":"event_msg","payload":{"type":"thread_goal_updated","goal":{"goal_id":"g1","objective":"ship it","status":"active","tokens_used":1,"time_used_seconds":2,"created_at":"2025-01-03T12:00:05Z","updated_at":"2025-01-03T12:00:05Z"}}}"#.to_string(),
        // Unknown discriminator must stay on the typed path.
        r#"{"timestamp":"2025-01-03T12:00:06Z","type":"event_msg","payload":{"type":"some_future_event","data":1}}"#.to_string(),
        // A later preview discriminator forces the conservative fallback.
        r#"{"timestamp":"2025-01-03T12:00:07Z","type":"event_msg","payload":{"type":"token_count","note":"x","extra":{"type":"user_message","message":"hidden"}}}"#.to_string(),
        // Non-canonical shapes.
        r#"{"timestamp":"2025-01-03T12:00:08Z","type":"event_msg","payload":{"type":"token_count"},"extra":1}"#.to_string(),
        r#"{ "timestamp":"2025-01-03T12:00:09Z","type":"event_msg","payload":{"type":"token_count"}}"#.to_string(),
        // Response item (created_at fallback source).
        response_item_message("2025-01-03T12:00:10Z", "user", "hello"),
        // Last: the first user_message that lets `wants_more()` stop.
        user_message_event("the head message"),
    ];
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(920)), &lines);

    crate::list::set_head_summary_double_envelope_scan(false);
    crate::list::take_canonical_head_envelope_calls();
    let single = crate::list::read_head_summary(&path)
        .await
        .expect("single-scan head");
    // Guard the corpus against silent truncation: `wants_more()` stops at the
    // first `user_message`, so if a future edit moves it earlier, the shapes
    // after it would become dead data. Exactly one scan per non-empty line
    // proves every line below was actually visited.
    assert_eq!(
        crate::list::take_canonical_head_envelope_calls(),
        lines.len() + 1,
        "every corpus line must be scanned on the single-scan path"
    );
    crate::list::set_head_summary_double_envelope_scan(true);
    let double = crate::list::read_head_summary(&path)
        .await
        .expect("double-scan head");
    crate::list::set_head_summary_double_envelope_scan(false);

    assert_eq!(
        single, double,
        "single-scan and two-scan paths must produce identical summaries"
    );

    // The same equivalence must hold for a CRLF file with no trailing newline.
    let crlf_path = temp.path().join("crlf.jsonl");
    let meta = format!(
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"session_meta","payload":{}}}"#,
        summary_meta(Uuid::from_u128(921))
    );
    let body = format!(
        "{meta}\r\n{}\r\n{}",
        inert_event("token_count", 0),
        user_message_event("crlf head message")
    );
    std::fs::write(&crlf_path, body).unwrap();

    crate::list::set_head_summary_double_envelope_scan(false);
    let single_crlf = crate::list::read_head_summary(&crlf_path)
        .await
        .expect("single-scan crlf");
    crate::list::set_head_summary_double_envelope_scan(true);
    let double_crlf = crate::list::read_head_summary(&crlf_path)
        .await
        .expect("double-scan crlf");
    crate::list::set_head_summary_double_envelope_scan(false);

    assert_eq!(single_crlf, double_crlf);
}

/// The head scan must compute the canonical envelope exactly once per line.
///
/// A correct-but-useless refactor would still call it twice per line, so this
/// asserts the single-scan count is exactly equal to the number of non-empty
/// lines (and the old path calls it more).
#[tokio::test]
async fn head_summary_computes_canonical_envelope_once_per_line() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let inert = |kind: &str| {
        format!(
            r#"{{"timestamp":"2025-01-03T12:00:03Z","type":"event_msg","payload":{{"type":"{kind}"}}}}"#
        )
    };
    // `user_message` goes last so `wants_more()` does not cut the scan short:
    // every line below must actually be visited for the count to mean anything.
    let lines = vec![
        big_turn_context("t1", 10_000),
        inert("item_completed"),
        inert("token_count"),
        compacted_line("2025-01-03T12:00:04Z"),
        response_item_message("2025-01-03T12:00:10Z", "user", "hello"),
        user_message_event("head message"),
    ];
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(922)), &lines);
    let nonempty_lines = lines.len() + 1; // + the session_meta header

    crate::list::set_head_summary_double_envelope_scan(false);
    crate::list::take_canonical_head_envelope_calls();
    let _ = crate::list::read_head_summary(&path)
        .await
        .expect("single-scan head");
    let single_calls = crate::list::take_canonical_head_envelope_calls();

    crate::list::set_head_summary_double_envelope_scan(true);
    crate::list::take_canonical_head_envelope_calls();
    let _ = crate::list::read_head_summary(&path)
        .await
        .expect("double-scan head");
    let double_calls = crate::list::take_canonical_head_envelope_calls();
    crate::list::set_head_summary_double_envelope_scan(false);

    // Every line is visited, so the single-scan path calls the envelope scan
    // exactly once per line. That exact equality is what proves the scan
    // actually ran over the whole corpus rather than exiting early.
    assert_eq!(
        single_calls, nonempty_lines,
        "single-scan path must call canonical_head_envelope exactly once per line"
    );
    // The old path scanned again inside each predicate, so it must call the
    // scan more often than the single-scan path on the same lines.
    assert!(
        double_calls > single_calls,
        "the optimization must reduce envelope scans: single={single_calls} double={double_calls}"
    );
}

/// An empty file must keep returning the same (default) summary.
#[tokio::test]
async fn head_summary_skip_preserves_empty_file_summary() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("empty.jsonl");
    std::fs::write(&path, "").unwrap();

    crate::list::set_head_summary_skip_disabled(true);
    let typed = crate::list::read_head_summary(&path).await;
    crate::list::set_head_summary_skip_disabled(false);
    let optimized = crate::list::read_head_summary(&path).await;

    assert_eq!(
        typed.map(|s| format!("{s:?}")).map_err(|e| e.kind()),
        optimized.map(|s| format!("{s:?}")).map_err(|e| e.kind()),
        "an empty file must behave identically with and without the skip"
    );
}

/// Every discriminator `event_msg_preview` can turn into a preview must be one
/// the head fast path never skips.
///
/// `resume_head_line_is_inert` skips known `event_msg` discriminators that are
/// not in `RESUME_HEAD_EVENT_DISCRIMINATORS`. If a preview source were missing
/// from that list, its lines would be silently dropped and no other test would
/// notice. This test pins the coupling structurally.
#[test]
fn preview_sources_are_never_skipped_by_the_head_fast_path() {
    for source in crate::list::EVENT_MSG_PREVIEW_DISCRIMINATORS {
        assert!(
            crate::list::RESUME_HEAD_EVENT_DISCRIMINATORS.contains(&source),
            "{source:?} can produce a preview but is not in RESUME_HEAD_EVENT_DISCRIMINATORS, \
             so the head fast path could skip it"
        );
    }
}

/// A filtered-out file must stop scanning right after `session_meta` instead of
/// reading the whole head window, and the early stop must not change the fact
/// that the file is rejected.
#[tokio::test]
async fn head_scan_filter_stops_after_session_meta_for_rejected_source() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // An `exec`-sourced thread with a large, summary-irrelevant body. The
    // default interactive filter drops it, so its head must not be read in full.
    let mut meta = summary_meta(Uuid::from_u128(930));
    meta["source"] = serde_json::json!("exec");
    let mut lines = Vec::new();
    for index in 0..40 {
        lines.push(big_turn_context(&format!("turn-{index}"), 100_000));
    }
    lines.push(user_message_event("hidden subagent message"));
    write_head_summary_fixture(&path, meta, &lines);

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    crate::list::take_head_bytes_read();
    let summary = crate::list::read_head_summary_for_listing_with_sources(&path, interactive).await;
    let bytes_read = crate::list::take_head_bytes_read();

    assert!(
        summary.is_none(),
        "a non-interactive-sourced thread must be filtered out"
    );
    // The meta line alone is tiny; reading the whole body would be ~4MB.
    assert!(
        bytes_read < 64 * 1024,
        "filter push-down must stop after session_meta, read {bytes_read} bytes"
    );
}

/// `read_session_meta_line` must decode only the leading record. The cold
/// resume path calls it several times per `thread/read`; collecting the whole
/// `HEAD_RECORD_LIMIT` window made each call parse multi-megabyte bodies that
/// the caller never looks at.
#[tokio::test]
async fn read_session_meta_line_stops_after_the_leading_record() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let uuid = Uuid::from_u128(934);
    let mut lines = Vec::new();
    for index in 0..9 {
        lines.push(big_turn_context(&format!("turn-{index}"), 400_000));
    }
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    crate::list::take_head_bytes_read();
    crate::list::take_head_records_decoded();
    let meta_line = crate::list::read_session_meta_line(&path)
        .await
        .expect("meta line should be readable");
    let bytes_read = crate::list::take_head_bytes_read();
    let records_decoded = crate::list::take_head_records_decoded();

    assert_eq!(meta_line.meta.id.to_string(), uuid.to_string());
    // Only the tiny `session_meta` line may be read/decoded; the ~3.6MB body
    // below it must never be decoded. `HEAD_RECORD_LIMIT` decodes would mean the
    // old whole-window projection came back.
    assert!(
        bytes_read < 64 * 1024,
        "read_session_meta_line must stop after the leading record, read {bytes_read} bytes"
    );
    assert!(
        records_decoded <= 1,
        "read_session_meta_line decoded {records_decoded} head records, expected at most 1"
    );
}

/// Equivalence: the optimized first-record read returns exactly what the old
/// `read_head_for_summary(..).first()` projection produced for a canonical
/// rollout whose first line is `session_meta`.
#[tokio::test]
async fn read_session_meta_line_matches_head_first_record() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let uuid = Uuid::from_u128(935);
    let lines = vec![
        big_turn_context("leading-context", 100),
        user_message_event("hello"),
    ];
    write_head_summary_fixture(&path, summary_meta(uuid), &lines);

    let reference = crate::list::reference_head_for_summary_for_tests(&path)
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("reference head must contain session_meta");
    let reference: protocol::protocol::SessionMetaLine =
        serde_json::from_value(reference).expect("reference first record is session_meta");
    let optimized = crate::list::read_session_meta_line(&path).await.unwrap();
    assert_eq!(
        serde_json::to_value(optimized).unwrap(),
        serde_json::to_value(reference).unwrap(),
        "optimized first-record read must match the old head projection"
    );
}

/// A rollout that does not start with `session_meta` still fails, so the
/// optimized reader cannot start accepting malformed/legacy heads.
#[tokio::test]
async fn read_session_meta_line_rejects_leading_response_item() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let mut file = File::create(&path).unwrap();
    writeln!(
        file,
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"response_item","payload":{{"type":"message","role":"user","content":[{{"type":"input_text","text":"no meta here"}}]}}}}"#
    )
    .unwrap();
    drop(file);

    let error = crate::list::read_session_meta_line(&path)
        .await
        .expect_err("a rollout without leading session_meta must be rejected");
    assert!(
        error
            .to_string()
            .contains("does not start with session metadata"),
        "unexpected error: {error}"
    );
}

/// Legacy/foreign rollouts can carry non-meta records before `session_meta`.
/// The optimized reader must skip them exactly like the old head projection and
/// still return the meta line.
#[tokio::test]
async fn read_session_meta_line_skips_leading_non_meta_records() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let uuid = Uuid::from_u128(936);
    let mut file = File::create(&path).unwrap();
    writeln!(file, "{}", big_turn_context("leading-context", 64)).unwrap();
    writeln!(file).unwrap();
    writeln!(file, "{}", user_message_event("leading message")).unwrap();
    writeln!(
        file,
        r#"{{"timestamp":"2025-01-03T12:00:00Z","type":"session_meta","payload":{}}}"#,
        summary_meta(uuid)
    )
    .unwrap();
    drop(file);

    let reference = crate::list::reference_head_for_summary_for_tests(&path)
        .await
        .unwrap()
        .into_iter()
        .next()
        .expect("reference head must contain session_meta");
    let reference: protocol::protocol::SessionMetaLine =
        serde_json::from_value(reference).expect("reference first kept record is session_meta");
    let optimized = crate::list::read_session_meta_line(&path)
        .await
        .expect("leading non-meta records must be skipped");
    assert_eq!(
        serde_json::to_value(optimized).unwrap(),
        serde_json::to_value(reference).unwrap(),
        "skipping leading non-meta records must not change the returned meta line"
    );
}

/// The filter push-down must not change which files are kept: a file whose
/// source passes the filter still yields the full summary.
#[tokio::test]
async fn head_scan_filter_keeps_allowed_source_intact() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let lines = vec![
        big_turn_context("t1", 1_000),
        user_message_event("kept message"),
    ];
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(931)), &lines);

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    let summary = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("allowed source must be kept");
    assert_eq!(summary.source_for_test(), Some(&SessionSource::VSCode));
    assert_eq!(summary.first_user_message_for_test(), Some("kept message"));
    assert_eq!(summary.preview_for_test(), Some("kept message"));
}

/// A rejected file must produce exactly the same outcome as filtering a full
/// summary after the fact.
#[tokio::test]
async fn head_scan_filter_matches_post_filter_outcome() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let mut meta = summary_meta(Uuid::from_u128(932));
    meta["source"] = serde_json::json!("exec");
    write_head_summary_fixture(&path, meta, &[user_message_event("dropped")]);

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    let pushed_down = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .is_some();
    let full = crate::list::read_head_summary(&path).await.unwrap();
    let post_filtered = full
        .source_for_test()
        .is_some_and(|source| interactive.contains(source));
    assert_eq!(pushed_down, post_filtered);
}

/// The byte cap bounds post-meta reads and never reads past it.
#[tokio::test]
async fn head_scan_byte_cap_bounds_oversized_line() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // A ~9MB preview-bearing line after the meta line: larger than the 6MB
    // post-meta cap, so it must be truncated rather than read in full.
    let huge = big_turn_context("huge", 9 * 1024 * 1024);
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(933)), &[huge]);

    crate::list::take_head_bytes_read();
    let _ = crate::list::read_head_summary(&path).await.unwrap();
    let bytes_read = crate::list::take_head_bytes_read();

    assert!(
        bytes_read <= 6 * 1024 * 1024 + 64 * 1024,
        "post-meta reads must stay within the byte cap, read {bytes_read} bytes"
    );
}

/// A thread whose `session_meta` line exceeds the post-meta byte cap must still
/// be listed. The meta line is read unbounded, so the cap can only bound the
/// preview scan that follows it.
#[tokio::test]
async fn head_scan_large_session_meta_is_still_listed() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // Give the meta line a >6MB padding field so it alone blows past the cap.
    let mut meta = summary_meta(Uuid::from_u128(935));
    meta["big_field"] = serde_json::json!("x".repeat(7 * 1024 * 1024));
    write_head_summary_fixture(&path, meta, &[user_message_event("after big meta")]);

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    let summary = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("a >6MB session_meta must still yield a listable summary");
    assert_eq!(summary.source_for_test(), Some(&SessionSource::VSCode));
    assert_eq!(
        summary.first_user_message_for_test(),
        Some("after big meta"),
        "preview lines after a huge meta must still be scanned"
    );
}

/// When the byte cap truncates a line in the middle of a multi-byte UTF-8
/// character, the half-line must be ignored rather than aborting the scan and
/// dropping the thread.
#[tokio::test]
async fn head_scan_truncation_mid_utf8_keeps_thread_listed() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    // A >6MB turn_context whose payload is Chinese (3 bytes/char) so the 6MB
    // cut can land mid-character. The prefix is a fixed ASCII string; the CJK
    // run starts right after it. We pad the front so that the 6MB cut offset,
    // measured from the start of this line, falls inside a 3-byte character.
    let prefix = r#"{"timestamp":"2025-01-03T12:00:01Z","type":"turn_context","payload":{"turn_id":"big","cwd":"/tmp","model":""#;
    // 6MB is divisible by 3, so `cut % 3 == (6MB - prefix_len) % 3`. Choose a
    // front pad so that `(shift + prefix_len) % 3 != 0`, guaranteeing the cut
    // lands mid-character.
    let prefix_len = prefix.len();
    let shift = (1 + 3 - prefix_len % 3) % 3;
    let chinese = "中".repeat(3 * 1024 * 1024);
    let padded = format!("{}{}{}\"}}}}", " ".repeat(shift), prefix, chinese);
    // Sanity-check the alignment premise: the cut must be mid-character.
    assert_ne!(
        (6 * 1024 * 1024 - shift - prefix_len) % 3,
        0,
        "test setup must place the 6MB cut mid-character"
    );
    write_head_summary_fixture(&path, summary_meta(Uuid::from_u128(937)), &[padded]);

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    crate::list::take_head_bytes_read();
    let summary = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("a mid-UTF-8 truncation must not drop the thread");
    let bytes_read = crate::list::take_head_bytes_read();
    assert_eq!(summary.source_for_test(), Some(&SessionSource::VSCode));
    // The oversized line is ignored, so no preview was captured from it.
    assert_eq!(summary.preview_for_test(), None);
    assert_eq!(summary.first_user_message_for_test(), None);
    assert!(
        bytes_read <= 6 * 1024 * 1024 + 64 * 1024,
        "post-meta reads must stay within the cap, read {bytes_read} bytes"
    );
}

/// A memoized summary read under one filter must still be filtered correctly
/// when the same file is read under a different filter.
#[tokio::test]
async fn head_summary_memo_respects_filter_on_hit() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    let mut meta = summary_meta(Uuid::from_u128(936));
    meta["source"] = serde_json::json!("exec");
    write_head_summary_fixture(&path, meta, &[user_message_event("exec thread")]);
    crate::list::clear_head_summary_cache();

    // First read with no source filter caches the summary.
    let unfiltered = crate::list::read_head_summary_for_listing_with_sources(&path, &[])
        .await
        .expect("no filter keeps the thread");
    assert_eq!(unfiltered.source_for_test(), Some(&SessionSource::Exec));

    // The cached summary must still be rejected by the interactive filter.
    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    crate::list::take_head_cache_hits();
    let filtered =
        crate::list::read_head_summary_for_listing_with_sources(&path, interactive).await;
    assert!(
        filtered.is_none(),
        "a cached exec summary must still be filtered out for interactive sources"
    );
    assert_eq!(
        crate::list::take_head_cache_hits(),
        1,
        "the filtered read should be served from the memo and then rejected"
    );
}

/// The memo must serve a repeat read from cache and re-read after the file grows.
#[tokio::test]
async fn head_summary_memo_hits_then_invalidates_on_growth() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("rollout.jsonl");
    write_head_summary_fixture(
        &path,
        summary_meta(Uuid::from_u128(934)),
        &[user_message_event("first")],
    );
    crate::list::clear_head_summary_cache();

    let interactive = crate::INTERACTIVE_SESSION_SOURCES.as_slice();
    let first = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("first read");

    crate::list::take_head_cache_hits();
    let second = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("cached read");
    assert_eq!(first, second);
    assert_eq!(
        crate::list::take_head_cache_hits(),
        1,
        "the second read must be served from the memo"
    );

    // Appending a line changes (len, mtime); the memo must re-read.
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap();
    writeln!(file, "{}", big_turn_context("t2", 16)).unwrap();
    drop(file);

    crate::list::take_head_cache_hits();
    let _ = crate::list::read_head_summary_for_listing_with_sources(&path, interactive)
        .await
        .expect("post-append read");
    assert_eq!(
        crate::list::take_head_cache_hits(),
        0,
        "a changed file must not be served from the memo"
    );
}

/// Measurement-only: on real rollout files, compare the head-window preview
/// probe against the bounded head scan a probe hit falls through to, and report
/// probe hits / false positives plus each step's cost. This has no assertions
/// and carries no regression responsibility; it only prints timings. Ignored by
/// default. Run with:
///   RESTORE_MEASURE_ROLLOUTS=<dir-or-comma-separated-files> \
///     cargo test --release -p rollout --lib -- \
///     measure_head_probe_vs_scan --ignored --nocapture
///
/// Cost accounting notes:
/// - `probe` calls `head_window_may_contain_preview`; `scan` calls the raw
///   `read_head_summary_accumulator`, which does not touch the process-wide
///   head-summary memo, so both buckets measure real per-call work.
/// - `degraded_full_read` is the exact function `read_thread_from_rollout_path`
///   calls. It goes through `read_head_summary_for_listing`, which is memoized,
///   so the memo is cleared before every iteration; otherwise all but the first
///   iteration would be served from cache.
/// - `cold_first_scan` records the first (cold page-cache) head scan before any
///   probe or repeat read warms the file.
#[tokio::test]
#[ignore = "requires RESTORE_MEASURE_ROLLOUTS"]
async fn measure_head_probe_vs_scan() {
    let Ok(spec) = std::env::var("RESTORE_MEASURE_ROLLOUTS") else {
        eprintln!("RESTORE_MEASURE_ROLLOUTS not set; skipping");
        return;
    };
    let mut paths: Vec<std::path::PathBuf> = Vec::new();
    for part in spec.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let p = std::path::PathBuf::from(part);
        if p.is_dir() {
            let mut stack = vec![p];
            while let Some(dir) = stack.pop() {
                let rd = match std::fs::read_dir(&dir) {
                    Ok(rd) => rd,
                    Err(_) => continue,
                };
                for entry in rd.flatten() {
                    let path = entry.path();
                    if path.is_dir() {
                        stack.push(path);
                    } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl") {
                        paths.push(path);
                    }
                }
            }
        } else {
            paths.push(p);
        }
    }
    paths.sort();

    const ITER: u32 = 5;
    let mut probe_hits = 0usize;
    let mut probe_misses = 0usize;
    let mut true_preview = 0usize;
    let mut false_positive = 0usize;
    let mut probe_total = std::time::Duration::ZERO;
    let mut scan_total = std::time::Duration::ZERO;
    let mut full_read_total = std::time::Duration::ZERO;
    let mut hit_scan_total = std::time::Duration::ZERO;
    let mut miss_scan_total = std::time::Duration::ZERO;
    let mut max_scan = std::time::Duration::ZERO;
    let mut max_scan_path = std::path::PathBuf::new();
    let mut max_cold_scan = std::time::Duration::ZERO;
    let mut max_cold_path = std::path::PathBuf::new();
    let mut cold_total = std::time::Duration::ZERO;
    let mut scan_over_30 = 0usize;

    for path in &paths {
        // Cold first read: no prior probe or repeat read has warmed this file.
        let cold_started = std::time::Instant::now();
        let cold_acc = crate::list::read_head_summary_accumulator(path)
            .await
            .expect("cold scan");
        let cold_scan = cold_started.elapsed();
        let cold_preview = cold_acc.summary().preview_for_test().is_some()
            || cold_acc.summary().first_user_message_for_test().is_some();
        cold_total += cold_scan;
        if cold_scan > max_cold_scan {
            max_cold_scan = cold_scan;
            max_cold_path = path.clone();
        }

        let probe_started = std::time::Instant::now();
        let mut probe = false;
        for _ in 0..ITER {
            probe = crate::list::head_window_may_contain_preview(path)
                .await
                .unwrap_or(false);
        }
        let probe_per = probe_started.elapsed() / ITER;

        let scan_started = std::time::Instant::now();
        let mut scan_preview = false;
        let mut single_max = std::time::Duration::ZERO;
        for _ in 0..ITER {
            // Bypass the memo by going through the raw accumulator path.
            let one = std::time::Instant::now();
            let acc = crate::list::read_head_summary_accumulator(path)
                .await
                .expect("scan");
            single_max = single_max.max(one.elapsed());
            let s = acc.summary();
            scan_preview =
                s.preview_for_test().is_some() || s.first_user_message_for_test().is_some();
        }
        let scan_per = scan_started.elapsed() / ITER;
        if single_max > max_scan {
            max_scan = single_max;
            max_scan_path = path.clone();
        }

        // End-to-end degradation path: `read_thread_item_from_rollout` ->
        // `build_thread_item` -> `read_head_summary_for_listing`, which is
        // memoized, so clear the memo before each iteration to measure the real
        // (memo-miss) cost a probe hit actually pays.
        let full_started = std::time::Instant::now();
        for _ in 0..ITER {
            crate::list::clear_head_summary_cache();
            let _ = crate::list::read_thread_item_from_rollout(path.clone()).await;
        }
        let full_per = full_started.elapsed() / ITER;

        probe_total += probe_per;
        scan_total += scan_per;
        full_read_total += full_per;
        if probe {
            probe_hits += 1;
            hit_scan_total += scan_per;
            if scan_preview || cold_preview {
                true_preview += 1;
            } else {
                false_positive += 1;
            }
        } else {
            probe_misses += 1;
            miss_scan_total += scan_per;
        }
        if scan_per.as_millis() >= 30 {
            scan_over_30 += 1;
        }
    }

    let n = paths.len();
    let per = |d: std::time::Duration| d.as_secs_f64() * 1000.0 / n.max(1) as f64;
    eprintln!("files: {n}");
    eprintln!(
        "probe hits: {probe_hits} (true preview {true_preview}, false positive {false_positive}); misses: {probe_misses}"
    );
    if probe_hits > 0 {
        eprintln!(
            "  false-positive rate among hits: {:.1}%",
            false_positive as f64 * 100.0 / probe_hits as f64
        );
    }
    eprintln!("probe avg: {:.3} ms/file", per(probe_total));
    eprintln!(
        "scan  avg (warm, memo-bypassing): {:.3} ms/file",
        per(scan_total)
    );
    eprintln!(
        "degraded_full_read avg (memo cleared each iter): {:.3} ms/file",
        per(full_read_total)
    );
    eprintln!("cold_first_scan avg: {:.3} ms/file", per(cold_total));
    eprintln!(
        "max cold head scan: {:.3} ms ({})",
        max_cold_scan.as_secs_f64() * 1000.0,
        max_cold_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
    );
    eprintln!(
        "max warm head scan: {:.3} ms ({})",
        max_scan.as_secs_f64() * 1000.0,
        max_scan_path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("?")
    );
    if probe_hits > 0 {
        eprintln!(
            "  probe-hit  scan avg: {:.3} ms",
            hit_scan_total.as_secs_f64() * 1000.0 / probe_hits as f64
        );
    }
    if probe_misses > 0 {
        eprintln!(
            "  probe-miss scan avg: {:.3} ms",
            miss_scan_total.as_secs_f64() * 1000.0 / probe_misses as f64
        );
    }
    eprintln!("files with warm scan >=30ms: {scan_over_30}");

    // Fast-path components the probe-negative branch actually executes. The
    // production call resolves the *file* path (`metadata.rollout_path`), not
    // the directory, so mirror that here.
    let mut resolve_total = std::time::Duration::ZERO;
    let mut meta_total = std::time::Duration::ZERO;
    for path in &paths {
        let rs = std::time::Instant::now();
        let _ = crate::recorder::resolve_current_segment_path(path).await;
        resolve_total += rs.elapsed();
        let ms = std::time::Instant::now();
        let _ = crate::list::read_session_meta_line(path).await;
        meta_total += ms.elapsed();
    }
    eprintln!(
        "fast-path resolve_current_segment_path(file) avg: {:.3} ms/file",
        per(resolve_total)
    );
    eprintln!(
        "fast-path read_session_meta_line avg: {:.3} ms/file",
        per(meta_total)
    );

}

/// The next-page cursor uses the same clock as candidate ordering (head
/// segment mtime) rather than the item's display `updated_at` fallback.
#[tokio::test]
async fn test_next_cursor_uses_head_mtime_clock() {
    let temp = TempDir::new().unwrap();
    let home = temp.path();
    let u1 = Uuid::from_u128(501);
    let u2 = Uuid::from_u128(502);
    let u3 = Uuid::from_u128(503);
    for (ts, uuid) in [
        ("2025-03-01T09-00-00", u1),
        ("2025-03-02T09-00-00", u2),
        ("2025-03-03T09-00-00", u3),
    ] {
        let (dt, _) = write_session_file(home, ts, uuid, 1, Some(SessionSource::VSCode)).unwrap();
        // Give all three files the same mtime so the ordering clock is equal
        // and the tie-break is the reversed uuid, independent of created_at.
        let path = home
            .join("sessions")
            .join(format!("{:04}", dt.year()))
            .join(format!("{:02}", u8::from(dt.month())))
            .join(format!("{:02}", dt.day()))
            .join(format!("rollout-{ts}-{uuid}.jsonl"));
        let file = File::options().write(true).open(&path).unwrap();
        file.set_times(FileTimes::new().set_modified(std::time::SystemTime::UNIX_EPOCH))
            .unwrap();
    }

    let provider_filter = provider_vec(&[TEST_PROVIDER]);
    let page = get_threads(
        home,
        1,
        None,
        ThreadSortKey::UpdatedAt,
        INTERACTIVE_SESSION_SOURCES.as_slice(),
        Some(provider_filter.as_slice()),
        None,
        TEST_PROVIDER,
    )
    .await
    .unwrap();
    assert_eq!(page.items.len(), 1);
    let cursor = page.next_cursor.expect("cursor");
    assert_eq!(cursor.timestamp(), OffsetDateTime::UNIX_EPOCH);
    assert!(page.items[0].updated_at.is_some());
}
