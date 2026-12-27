use crate::ARCHIVED_SESSIONS_SUBDIR;
use crate::SESSIONS_SUBDIR;
use crate::layout;
use crate::list;
use crate::recorder::RolloutRecorder;
use crate::state_db::normalize_cwd_for_state_db;
use chrono::DateTime;
use chrono::NaiveDateTime;
use chrono::Timelike;
use chrono::Utc;
use protocol::ThreadId;
use protocol::protocol::AskForApproval;
use protocol::protocol::RolloutItem;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use state::BackfillState;
use state::BackfillStats;
use state::BackfillStatus;
use state::DB_ERROR_METRIC;
use state::DB_METRIC_BACKFILL;
use state::DB_METRIC_BACKFILL_DURATION_MS;
use state::ExtractionOutcome;
use state::ThreadMetadataBuilder;
use state::apply_rollout_item;
use state::file_modified_time_utc;
use std::path::Path;
use std::path::PathBuf;
use tracing::info;
use tracing::warn;

const ROLLOUT_PREFIX: &str = "rollout-";
const ROLLOUT_SUFFIX: &str = ".jsonl";
/// Legacy append-only title index. It is no longer written; it is read once at
/// startup only to migrate titles that older builds stored nowhere else.
const LEGACY_SESSION_INDEX_FILE: &str = "session_index.jsonl";
const BACKFILL_BATCH_SIZE: usize = 200;
#[cfg(not(test))]
const BACKFILL_LEASE_SECONDS: i64 = 900;
#[cfg(test)]
const BACKFILL_LEASE_SECONDS: i64 = 1;

fn builder_from_session_meta(
    session_meta: &SessionMetaLine,
    rollout_path: &Path,
) -> Option<ThreadMetadataBuilder> {
    let created_at = parse_timestamp_to_utc(session_meta.meta.timestamp.as_str())?;
    let mut builder = ThreadMetadataBuilder::new(
        session_meta.meta.id,
        rollout_path.to_path_buf(),
        created_at,
        session_meta.meta.source.clone(),
    );
    builder.model_provider = session_meta.meta.model_provider.clone();
    builder.agent_nickname = session_meta.meta.agent_nickname.clone();
    builder.agent_role = session_meta.meta.agent_role.clone();
    builder.cwd = session_meta.meta.cwd.clone();
    builder.cli_version = Some(session_meta.meta.cli_version.clone());
    builder.sandbox_policy = SandboxPolicy::new_read_only_policy();
    builder.approval_mode = AskForApproval::OnRequest;
    if let Some(git) = session_meta.git.as_ref() {
        builder.git_sha = git.commit_hash.as_ref().map(|sha| sha.0.clone());
        builder.git_branch = git.branch.clone();
        builder.git_origin_url = git.repository_url.clone();
    }
    Some(builder)
}

pub fn builder_from_items(
    items: &[RolloutItem],
    rollout_path: &Path,
) -> Option<ThreadMetadataBuilder> {
    if let Some(session_meta) = items.iter().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => Some(meta_line),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    }) && let Some(builder) = builder_from_session_meta(session_meta, rollout_path)
    {
        return Some(builder);
    }

    // Rollout names no longer encode a timestamp. When the items carry no
    // `session_meta`, fall back to the file's mtime for `created_at` and take
    // the thread id from the rollout name.
    let uuid = layout::parse_uuid_from_rollout_path(rollout_path)?;
    // `rollout_path` may be the thread container directory; use the head
    // segment's mtime so `created_at` shares the listing's clock.
    let mtime_path = if rollout_path.is_dir() {
        layout::directory_base_segment_path(rollout_path)
    } else {
        rollout_path.to_path_buf()
    };
    let created_at = std::fs::metadata(&mtime_path)
        .and_then(|meta| meta.modified())
        .map(DateTime::<Utc>::from)
        .unwrap_or(DateTime::<Utc>::UNIX_EPOCH)
        .with_nanosecond(0)?;
    let id = ThreadId::from_string(&uuid.to_string()).ok()?;
    Some(ThreadMetadataBuilder::new(
        id,
        rollout_path.to_path_buf(),
        created_at,
        SessionSource::default(),
    ))
}

pub async fn extract_metadata_from_rollout(
    rollout_path: &Path,
    default_provider: &str,
) -> anyhow::Result<ExtractionOutcome> {
    Ok(extract_metadata_and_followups_from_rollout(rollout_path, default_provider)
        .await?
        .0)
}

/// Follow-up rows derived from the same rollout scan as the metadata.
pub struct RolloutFollowups {
    /// Thread id carried by the first `session_meta` record, when present.
    pub session_meta_id: Option<ThreadId>,
    pub dynamic_tools: Option<Vec<protocol::dynamic_tools::DynamicToolSpec>>,
    pub skills: Option<Vec<protocol::protocol::ThreadSkill>>,
}

/// Extract thread metadata and the follow-up rows that live alongside it in
/// one rollout scan.
///
/// Reconcile callers need the metadata, the session-meta dynamic tools, and the
/// latest `ThreadSkillsUpdated` event. Parsing the whole rollout once and
/// deriving all three avoids scanning the same file three times.
pub async fn extract_metadata_and_followups_from_rollout(
    rollout_path: &Path,
    default_provider: &str,
) -> anyhow::Result<(ExtractionOutcome, RolloutFollowups)> {
    let readable_path = if rollout_path.is_dir() {
        crate::recorder::resolve_current_segment_path(rollout_path).await?
    } else {
        rollout_path.to_path_buf()
    };
    let (items, _thread_id, parse_errors) =
        RolloutRecorder::load_rollout_items(rollout_path).await?;
    if items.is_empty() {
        return Err(anyhow::anyhow!(
            "empty session file: {}",
            rollout_path.display()
        ));
    }
    let builder = builder_from_items(items.as_slice(), rollout_path).ok_or_else(|| {
        anyhow::anyhow!(
            "rollout missing metadata builder: {}",
            rollout_path.display()
        )
    })?;
    let mut metadata = builder.build(default_provider);
    for item in &items {
        apply_rollout_item(&mut metadata, item, default_provider);
    }
    if let Some(updated_at) = file_modified_time_utc(readable_path.as_path()).await {
        metadata.updated_at = updated_at;
    }
    let dynamic_tools = items.iter().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => meta_line.meta.dynamic_tools.clone(),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    });
    let session_meta_id = items.iter().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => Some(meta_line.meta.id),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    });
    let skills = items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadSkillsUpdated(event)) => {
            Some(event.skills.clone())
        }
        RolloutItem::SessionMeta(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::EventMsg(_) => None,
    });
    Ok((
        ExtractionOutcome {
            metadata,
            memory_mode: items.iter().rev().find_map(|item| match item {
                RolloutItem::SessionMeta(meta_line) => meta_line.meta.memory_mode.clone(),
                RolloutItem::ResponseItem(_)
                | RolloutItem::Compacted(_)
                | RolloutItem::TurnContext(_)
                | RolloutItem::EventMsg(_) => None,
            }),
            parse_errors,
        },
        RolloutFollowups {
            session_meta_id,
            dynamic_tools,
            skills,
        },
    ))
}

pub(crate) async fn backfill_sessions(
    runtime: &state::StateRuntime,
    codex_home: &Path,
    default_provider: &str,
) {
    backfill_sessions_with_lease(
        runtime,
        codex_home,
        default_provider,
        BACKFILL_LEASE_SECONDS,
    )
    .await;
}

/// One-time best-effort migration of titles that older builds wrote only to the
/// legacy append-only `session_index.jsonl` sidecar (2026-01-30..2026-04-09, when
/// a rename persisted neither rollout nor SQLite metadata). Runs at state DB
/// startup before the backfill gate.
///
/// Only fills rows whose `title_initialized` is still 0, so it never overwrites
/// a canonical title. Idempotent and best-effort: any read/parse/write error is
/// logged and skipped. After this migration the sidecar is never read again.
pub(crate) async fn migrate_legacy_session_index_titles(
    runtime: &state::StateRuntime,
    codex_home: &Path,
) {
    let path = codex_home.join(LEGACY_SESSION_INDEX_FILE);
    if !tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return;
    }
    let Ok(contents) = tokio::fs::read_to_string(&path).await else {
        return;
    };
    // Append-only: later entries win, so keep the last name per id.
    let mut latest_by_id = std::collections::HashMap::<ThreadId, String>::new();
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(id) = value.get("id").and_then(|id| id.as_str()) else {
            continue;
        };
        let Some(name) = value.get("thread_name").and_then(|name| name.as_str()) else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            continue;
        }
        let Ok(thread_id) = ThreadId::from_string(id) else {
            continue;
        };
        latest_by_id.insert(thread_id, name.to_string());
    }
    let mut migrated = 0usize;
    for (thread_id, name) in latest_by_id {
        match runtime.set_thread_title_if_absent(thread_id, &name).await {
            Ok(true) => migrated += 1,
            Ok(false) => {}
            Err(err) => {
                warn!(
                    "failed to migrate legacy session index title for {thread_id}: {err}"
                );
            }
        }
    }
    if migrated > 0 {
        info!(
            "migrated {migrated} legacy session index title(s) from {}",
            path.display()
        );
    }
}

pub(crate) async fn backfill_sessions_with_lease(
    runtime: &state::StateRuntime,
    codex_home: &Path,
    default_provider: &str,
    backfill_lease_seconds: i64,
) {
    let timer = metrics_api::start_global_timer(DB_METRIC_BACKFILL_DURATION_MS, &[]);
    let backfill_state = match runtime.get_backfill_state().await {
        Ok(state) => state,
        Err(err) => {
            warn!(
                "failed to read backfill state at {}: {err}",
                codex_home.display()
            );
            BackfillState::default()
        }
    };
    if backfill_state.status == BackfillStatus::Complete {
        return;
    }
    let claimed = match runtime.try_claim_backfill(backfill_lease_seconds).await {
        Ok(claimed) => claimed,
        Err(err) => {
            warn!(
                "failed to claim backfill worker at {}: {err}",
                codex_home.display()
            );
            return;
        }
    };
    if !claimed {
        info!(
            "state db backfill already running at {}; skipping duplicate worker",
            codex_home.display()
        );
        return;
    }
    let mut backfill_state = match runtime.get_backfill_state().await {
        Ok(state) => state,
        Err(err) => {
            warn!(
                "failed to read claimed backfill state at {}: {err}",
                codex_home.display()
            );
            BackfillState {
                status: BackfillStatus::Running,
                ..Default::default()
            }
        }
    };
    if backfill_state.status != BackfillStatus::Running {
        if let Err(err) = runtime.mark_backfill_running().await {
            warn!(
                "failed to mark backfill running at {}: {err}",
                codex_home.display()
            );
        } else {
            backfill_state.status = BackfillStatus::Running;
        }
    }

    let sessions_root = codex_home.join(SESSIONS_SUBDIR);
    let archived_root = codex_home.join(ARCHIVED_SESSIONS_SUBDIR);
    let mut rollout_paths: Vec<BackfillRolloutPath> = Vec::new();
    for (root, archived) in [(sessions_root, false), (archived_root, true)] {
        if !tokio::fs::try_exists(&root).await.unwrap_or(false) {
            continue;
        }
        match collect_rollout_paths(&root).await {
            Ok(paths) => {
                rollout_paths.extend(paths.into_iter().map(|path| BackfillRolloutPath {
                    watermark: backfill_watermark_for_path(codex_home, &path),
                    path,
                    archived,
                }));
            }
            Err(err) => {
                warn!(
                    "failed to collect rollout paths under {}: {err}",
                    root.display()
                );
            }
        }
    }
    rollout_paths.sort_by(|a, b| a.watermark.cmp(&b.watermark));
    if let Some(last_watermark) = backfill_state.last_watermark.as_deref() {
        rollout_paths.retain(|entry| entry.watermark.as_str() > last_watermark);
    }

    let mut stats = BackfillStats {
        scanned: 0,
        upserted: 0,
        failed: 0,
    };
    let mut last_watermark = backfill_state.last_watermark.clone();
    for batch in rollout_paths.chunks(BACKFILL_BATCH_SIZE) {
        let failed_before_batch = stats.failed;
        for rollout in batch {
            stats.scanned = stats.scanned.saturating_add(1);
            match extract_metadata_from_rollout(&rollout.path, default_provider).await {
                Ok(outcome) => {
                    if outcome.parse_errors > 0 {
                        metrics_api::record_global_counter(
                            DB_ERROR_METRIC,
                            outcome.parse_errors as i64,
                            &[("stage", "backfill_sessions")],
                        );
                    }
                    let mut metadata = outcome.metadata;
                    metadata.cwd = normalize_cwd_for_state_db(&metadata.cwd);
                    // Legacy rollouts without a declared mode reconcile as
                    // 'enabled', matching the `threads.memory_mode` default.
                    let memory_mode = outcome.memory_mode.unwrap_or_else(|| "enabled".to_string());
                    if rollout.archived && metadata.archived_at.is_none() {
                        let fallback_archived_at = metadata.updated_at;
                        metadata.archived_at = file_modified_time_utc(&rollout.path)
                            .await
                            .or(Some(fallback_archived_at));
                    }
                    let thread_id = metadata.id;
                    // Merge the stored row and upsert in one IMMEDIATE transaction so a
                    // concurrent live writer cannot interleave a stale snapshot. The
                    // memory mode rides the same transaction so a partial write cannot
                    // leave new metadata with a stale mode.
                    let upsert_result = runtime
                        .update_thread_metadata_atomic_if_with_memory_mode(
                            thread_id,
                            Box::new(move |existing| {
                                if let Some(existing_metadata) = existing.as_ref() {
                                    metadata.prefer_existing_identity(existing_metadata);
                                    metadata.prefer_existing_git_info(existing_metadata);
                                    metadata.prefer_existing_subscriptions(existing_metadata);
                                    metadata
                                        .prefer_existing_reconciled_run_config(existing_metadata);
                                }
                                Some(metadata)
                            }),
                            memory_mode.as_str(),
                        )
                        .await;
                    if let Err(err) = upsert_result {
                        stats.failed = stats.failed.saturating_add(1);
                        warn!("failed to upsert rollout {}: {err}", rollout.path.display());
                    } else {
                        stats.upserted = stats.upserted.saturating_add(1);
                        if let Ok(meta_line) = list::read_session_meta_line(&rollout.path).await {
                            if let Err(err) = runtime
                                .persist_dynamic_tools(
                                    meta_line.meta.id,
                                    meta_line.meta.dynamic_tools.as_deref(),
                                )
                                .await
                            {
                                warn!(
                                    "failed to backfill dynamic tools {}: {err}",
                                    rollout.path.display()
                                );
                            }
                        } else {
                            warn!(
                                "failed to read session meta for dynamic tools {}",
                                rollout.path.display()
                            );
                        }
                    }
                }
                Err(err) => {
                    stats.failed = stats.failed.saturating_add(1);
                    warn!(
                        "failed to extract rollout {}: {err}",
                        rollout.path.display()
                    );
                }
            }
        }

        if stats.failed > failed_before_batch {
            // Do not advance the watermark past a failed rollout: the next
            // backfill run must retry it instead of skipping it forever.
            warn!(
                "backfill batch at {} had failed rollouts; keeping watermark at {:?}",
                codex_home.display(),
                last_watermark
            );
            break;
        }
        if let Some(last_entry) = batch.last() {
            if let Err(err) = runtime
                .checkpoint_backfill(last_entry.watermark.as_str())
                .await
            {
                warn!(
                    "failed to checkpoint backfill at {}: {err}",
                    codex_home.display()
                );
            } else {
                last_watermark = Some(last_entry.watermark.clone());
            }
        }
    }
    if stats.failed == 0 {
        if let Err(err) = runtime
            .mark_backfill_complete(last_watermark.as_deref())
            .await
        {
            warn!(
                "failed to mark backfill complete at {}: {err}",
                codex_home.display()
            );
        }
    } else {
        // Leave the backfill state Running so the lease expires and the next
        // startup retries the unwatermarked rollouts.
        warn!(
            "backfill at {} had {} failed rollouts; not marking complete",
            codex_home.display(),
            stats.failed
        );
    }

    info!(
        "state db backfill scanned={}, upserted={}, failed={}",
        stats.scanned, stats.upserted, stats.failed
    );
    {
        metrics_api::record_global_counter(
            DB_METRIC_BACKFILL,
            stats.upserted as i64,
            &[("status", "upserted")],
        );
        metrics_api::record_global_counter(
            DB_METRIC_BACKFILL,
            stats.failed as i64,
            &[("status", "failed")],
        );
    }
    if let Some(timer) = timer.as_ref() {
        let status = if stats.failed == 0 {
            "success"
        } else if stats.upserted == 0 {
            "failed"
        } else {
            "partial_failure"
        };
        timer.record(&[("status", status)]);
    }
}

#[derive(Debug, Clone)]
struct BackfillRolloutPath {
    watermark: String,
    path: PathBuf,
    archived: bool,
}

fn backfill_watermark_for_path(codex_home: &Path, path: &Path) -> String {
    path.strip_prefix(codex_home)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn parse_timestamp_to_utc(ts: &str) -> Option<DateTime<Utc>> {
    const FILENAME_TS_FORMAT: &str = "%Y-%m-%dT%H-%M-%S";
    if let Ok(naive) = NaiveDateTime::parse_from_str(ts, FILENAME_TS_FORMAT) {
        let dt = DateTime::<Utc>::from_naive_utc_and_offset(naive, Utc);
        return dt.with_nanosecond(0);
    }
    if let Ok(dt) = DateTime::parse_from_rfc3339(ts) {
        return Some(dt.with_timezone(&Utc));
    }
    None
}

async fn collect_rollout_paths(root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut stack = vec![root.to_path_buf()];
    let mut paths = Vec::new();
    while let Some(dir) = stack.pop() {
        let mut read_dir = match tokio::fs::read_dir(&dir).await {
            Ok(read_dir) => read_dir,
            Err(err) => {
                warn!("failed to read directory {}: {err}", dir.display());
                continue;
            }
        };
        loop {
            let next_entry = match read_dir.next_entry().await {
                Ok(next_entry) => next_entry,
                Err(err) => {
                    warn!(
                        "failed to read directory entry under {}: {err}",
                        dir.display()
                    );
                    continue;
                }
            };
            let Some(entry) = next_entry else {
                break;
            };
            let path = entry.path();
            let file_type = match entry.file_type().await {
                Ok(file_type) => file_type,
                Err(err) => {
                    warn!("failed to read file type for {}: {err}", path.display());
                    continue;
                }
            };
            if file_type.is_dir() {
                let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                    stack.push(path);
                    continue;
                };
                if name.starts_with(ROLLOUT_PREFIX)
                    && let Some(head_path) = current_head_path_for_collection(path.as_path()).await
                {
                    paths.push(head_path);
                    continue;
                }
                stack.push(path);
                continue;
            }
            if !file_type.is_file() {
                continue;
            }
            let file_name = entry.file_name();
            let Some(name) = file_name.to_str() else {
                continue;
            };
            if name.starts_with(ROLLOUT_PREFIX)
                && name.ends_with(ROLLOUT_SUFFIX)
                && !name.contains(".compact-")
            {
                let path = crate::recorder::resolve_current_segment_path(path.as_path())
                    .await
                    .unwrap_or(path);
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

async fn current_head_path_for_collection(container: &Path) -> Option<PathBuf> {
    let head_path = crate::recorder::resolve_current_segment_path(container)
        .await
        .ok()
        .unwrap_or_else(|| layout::directory_base_segment_path(container));
    tokio::fs::try_exists(head_path.as_path())
        .await
        .unwrap_or(false)
        .then_some(head_path)
}

#[cfg(test)]
#[path = "metadata_tests.rs"]
mod tests;
