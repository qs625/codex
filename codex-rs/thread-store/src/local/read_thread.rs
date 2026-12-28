use chrono::DateTime;
use chrono::Utc;
use protocol::protocol::AskForApproval;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;
use protocol::protocol::SandboxPolicy;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::ThreadRunConfigUpdatedEvent;
use protocol::protocol::ThreadSkill;
use protocol::subscriptions::PersistedSubscription;
use rollout::RolloutRecorder;
use rollout::find_thread_path_by_id_str;
use rollout::latest_subscriptions_from_rollout_items;
use rollout::read_session_meta_line;
use rollout::read_thread_item_from_rollout;
use rollout::resolve_current_segment_path;
use state::ThreadMetadata;
use std::path::PathBuf;

use super::LocalThreadStore;
use super::helpers::parse_rfc3339;
use super::helpers::matching_rollout_file_name;
use super::helpers::find_rollout_path_for_thread;
use super::helpers::rollout_path_is_archived;
use super::helpers::stored_thread_from_rollout_item;
use super::live_writer;
use super::metadata::apply_sqlite_metadata_overlay_to_rollout_thread;
use super::metadata::prefer_rollout_summary_with_sqlite_metadata;
use super::metadata::read_sqlite_metadata;
use super::metadata::stored_thread_from_sqlite_metadata;
use super::metadata::stored_thread_from_sqlite_metadata_with_forked_from_id;
use crate::ReadThreadParams;
use crate::StoredThread;
use crate::StoredThreadHistory;
use crate::ThreadStoreError;
use crate::ThreadStoreResult;

pub(super) async fn read_thread(
    store: &LocalThreadStore,
    params: ReadThreadParams,
) -> ThreadStoreResult<StoredThread> {
    let thread_id = params.thread_id;
    if params.include_history
        && let Ok(rollout_path) = live_writer::rollout_path(store, thread_id).await
    {
        return read_live_writer_history(store, rollout_path, params.include_archived).await;
    }
    read_thread_after_writer_miss(store, params).await
}

#[cfg(any(test, feature = "test-support"))]
pub(super) async fn read_for_known_live_lifecycle(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) {
    if let Ok(path) = live_writer::rollout_path(store, thread_id).await {
        if store
            .state_db
            .as_ref()
            .is_some_and(|db| !db.can_omit_discarded_live_history_overlays())
        {
            let _ = read_live_writer_history(store, path, true).await;
        }
        return;
    }
    let _ = read_thread_after_writer_miss(
        store,
        ReadThreadParams {
            thread_id,
            include_archived: true,
            include_history: true,
        },
    )
    .await;
}

/// Answers the archived/active question from the metadata index alone.
///
/// `Ok(None)` means no metadata row could be read, so the caller must fall back
/// to the rollout-backed read to preserve the "file is archived" compatibility
/// case.
pub(super) async fn read_thread_archive_status(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) -> ThreadStoreResult<Option<crate::ThreadArchiveStatus>> {
    let Some(metadata) = read_sqlite_metadata(store, thread_id).await else {
        return Ok(None);
    };
    // Mirror the rollout-backed read: legacy files can already live under the
    // archived directory even when the metadata row was never marked archived.
    // Treating that as active would make deletion re-archive an already-moved
    // rollout and fail the "must be in sessions directory" check.
    Ok(Some(crate::ThreadArchiveStatus {
        archived: metadata.archived_at.is_some()
            || super::helpers::rollout_path_is_archived(
                store.config.codex_home.as_path(),
                metadata.rollout_path.as_path(),
            ),
    }))
}

async fn read_live_writer_history(
    store: &LocalThreadStore,
    path: std::path::PathBuf,
    include_archived: bool,
) -> ThreadStoreResult<StoredThread> {
    #[cfg(test)]
    store
        .live_writer_history_reads
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let thread = read_thread_by_rollout_path(store, path, include_archived, true).await?;
    let metadata = read_sqlite_metadata(store, thread.thread_id).await;
    Ok(overlay_sqlite_metadata_on_live_history(store, thread, metadata).await)
}

async fn read_thread_after_writer_miss(
    store: &LocalThreadStore,
    params: ReadThreadParams,
) -> ThreadStoreResult<StoredThread> {
    let thread_id = params.thread_id;
    if let Some(mut metadata) = read_sqlite_metadata(store, thread_id).await
        && (params.include_archived
            || (metadata.archived_at.is_none()
                && !rollout_path_is_archived(
                    store.config.codex_home.as_path(),
                    metadata.rollout_path.as_path(),
                )))
        && let Ok(head_path) = resolve_current_segment_path(metadata.rollout_path.as_path()).await
    {
        // An archived row whose rollout is gone has no live turn behind its
        // stored lifecycle, so a surviving `active`/`waiting` fact is stale, not
        // authority. Report it as a typed error instead of projecting active
        // work; the startup repair settles the persisted row, and a read of a
        // settled archived thread still succeeds.
        let stale_archived_active = metadata.archived_at.is_some()
            && matches!(
                metadata.thread_status,
                Some(
                    protocol::protocol::ThreadLifecycleStatus::Active { .. }
                        | protocol::protocol::ThreadLifecycleStatus::Waiting { .. }
                )
            )
            && !tokio::fs::try_exists(metadata.rollout_path.as_path())
                .await
                .unwrap_or(true);
        if stale_archived_active {
            return Err(ThreadStoreError::InvalidRequest {
                message: format!(
                    "archived rollout for thread id {thread_id} is missing; its stored lifecycle is stale"
                ),
            });
        }
        let history = if params.include_history {
            load_verified_sqlite_history(&head_path, thread_id).await
        } else {
            None
        };
        if !params.include_history || history.is_some() {
            metadata.rollout_path = head_path;
            let mut thread = match history.as_ref() {
                Some(history) => {
                    stored_thread_from_sqlite_metadata_with_forked_from_id(
                        store,
                        metadata,
                        history.forked_from_id,
                    )
                    .await
                }
                None => {
                    build_metadata_only_thread(store, metadata, params.include_archived, thread_id)
                        .await
                }
            };
            if let Some(history) = history {
                thread.history = Some(StoredThreadHistory {
                    thread_id,
                    items: history.items,
                });
            }
            return Ok(thread);
        }
    }

    let path = resolve_rollout_path(store, thread_id, params.include_archived)
        .await?
        .ok_or_else(|| ThreadStoreError::RolloutNotFound { thread_id })?;

    let thread = if params.include_history {
        read_thread_with_history_from_rollout_path(store, path).await?
    } else {
        read_thread_from_rollout_path(store, path).await?
    };
    if !params.include_archived && thread.archived_at.is_some() {
        return Err(ThreadStoreError::InvalidRequest {
            message: format!("thread {} is archived", thread.thread_id),
        });
    }
    Ok(thread)
}

/// Builds the metadata-only thread, reusing the rollout read's head scan.
///
/// The rollout read (`read_thread_from_rollout_path`) already scans the head for
/// the `SessionMetaLine`, which is where `forked_from_id` and the rollout
/// provider come from. Handing that value to the metadata projection drops a
/// second, byte-identical scan of the same file. When the rollout cannot be
/// read, the metadata projection still performs its own scan so the result
/// matches the previous behavior exactly.
async fn build_metadata_only_thread(
    store: &LocalThreadStore,
    metadata: ThreadMetadata,
    include_archived: bool,
    thread_id: protocol::ThreadId,
) -> StoredThread {
    // Fast path: when the rollout head window provably contains no preview
    // marker, the full rollout read below can only ever produce an empty
    // `preview`, which makes `usable` false, so its result is discarded in favor
    // of the SQLite projection anyway. Probing the same window for the
    // preview-only discriminators lets us skip that ~60ms scan and return the
    // identical SQLite projection directly. A probe hit (including a false
    // positive) falls through to the full read, so the result is byte-identical.
    // On any probe error we also fall through, preserving the old behavior.
    #[cfg(test)]
    let probe_negative = store
        .force_preview_probe_negative
        .load(std::sync::atomic::Ordering::Relaxed)
        || matches!(
            rollout::head_window_may_contain_preview(metadata.rollout_path.as_path()).await,
            Ok(false)
        );
    #[cfg(not(test))]
    let probe_negative =
        matches!(
            rollout::head_window_may_contain_preview(metadata.rollout_path.as_path()).await,
            Ok(false)
        );
    if probe_negative {
        // Reuse the same projection the unusable-summary branch below returns,
        // reading `forked_from_id` from the cheap leading `session_meta` record
        // (not a head scan) exactly as the full read would have supplied it.
        let forked_from_id = read_session_meta_line(metadata.rollout_path.as_path())
            .await
            .ok()
            .and_then(|meta_line| meta_line.meta.forked_from_id);
        return stored_thread_from_sqlite_metadata_with_forked_from_id(
            store,
            metadata,
            forked_from_id,
        )
        .await;
    }
    #[cfg(test)]
    store
        .metadata_only_full_head_reads
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let rollout_thread = read_thread_from_rollout_path(store, metadata.rollout_path.clone())
        .await
        .ok();
    let Some(rollout_thread) = rollout_thread else {
        return stored_thread_from_sqlite_metadata(store, metadata).await;
    };
    let forked_from_id = rollout_thread.forked_from_id;
    let sqlite_thread = stored_thread_from_sqlite_metadata_with_forked_from_id(
        store,
        metadata,
        forked_from_id,
    )
    .await;
    let usable = rollout_thread.thread_id == thread_id
        && (include_archived || rollout_thread.archived_at.is_none())
        && !rollout_thread.preview.is_empty();
    if usable {
        prefer_rollout_summary_with_sqlite_metadata(sqlite_thread, rollout_thread)
    } else {
        sqlite_thread
    }
}

/// Opt-in bucket timing for [`read_loaded_resume_thread`].
///
/// Guarded by the injected performance-timings gate, so a normal install pays
/// one relaxed atomic load and no clock reads. Buckets are sequential laps, so
/// they sum to the total. `sqlite_metadata` is accumulated from its own timed
/// read before the snapshot, and `overlay` covers only the two metadata
/// overlays applied after it. When enabled this probe is not *only* clock
/// laps: it also does one extra `tokio::fs::metadata` on the rollout segment
/// plus a `path.display().to_string()` to record `snapshot_bytes` /
/// `segment_path` (see the `probe.enabled()` block in
/// `read_loaded_resume_thread`).
struct ResumeReadProbe {
    lap: Option<std::time::Instant>,
    rollout_path: Option<std::time::Duration>,
    resolve_segment: Option<std::time::Duration>,
    load_snapshot: Option<std::time::Duration>,
    stored_thread: Option<std::time::Duration>,
    sqlite_metadata: Option<std::time::Duration>,
    overlay: Option<std::time::Duration>,
    sqlite_metadata_calls: usize,
    snapshot_bytes: Option<u64>,
    history_items: Option<usize>,
    segment_path: Option<String>,
}

impl ResumeReadProbe {
    fn start() -> Self {
        Self {
            lap: crate::phase_trace::phase_trace_enabled().then(std::time::Instant::now),
            rollout_path: None,
            resolve_segment: None,
            load_snapshot: None,
            stored_thread: None,
            sqlite_metadata: None,
            overlay: None,
            sqlite_metadata_calls: 0,
            snapshot_bytes: None,
            history_items: None,
            segment_path: None,
        }
    }

    fn enabled(&self) -> bool {
        self.lap.is_some()
    }

    /// Close the current lap and return its duration. Returns `None` when the
    /// probe is disabled, so callers can assign the result unconditionally.
    fn lap(&mut self) -> Option<std::time::Duration> {
        let started = self.lap?;
        let now = std::time::Instant::now();
        self.lap = Some(now);
        Some(now.duration_since(started))
    }

    fn emit(mut self, thread_id: protocol::ThreadId, found: bool) {
        if !self.enabled() {
            return;
        }
        // `overlay` is already closed by the inner function and covers only
        // the two overlays: the SQLite row was read earlier, before the
        // snapshot, so `sqlite_metadata` is its own sequential lap and is
        // summed into `total` alongside the others.
        self.lap = None;
        let total = [
            self.rollout_path,
            self.resolve_segment,
            self.sqlite_metadata,
            self.load_snapshot,
            self.stored_thread,
            self.overlay,
        ]
        .into_iter()
        .flatten()
        .sum::<std::time::Duration>();
        let ms = |value: Option<std::time::Duration>| {
            value.map(|duration| duration.as_secs_f64() * 1000.0)
        };
        tracing::info!(
            target: "app_server.performance",
            event = "resume_projected_read_phases",
            thread_id = %thread_id,
            found,
            rollout_path_ms = ms(self.rollout_path),
            resolve_segment_ms = ms(self.resolve_segment),
            load_snapshot_ms = ms(self.load_snapshot),
            stored_thread_from_snapshot_ms = ms(self.stored_thread),
            sqlite_metadata_ms = ms(self.sqlite_metadata),
            sqlite_metadata_calls = self.sqlite_metadata_calls,
            overlay_ms = ms(self.overlay),
            total_ms = ms(Some(total)),
            snapshot_bytes = self.snapshot_bytes,
            history_items = self.history_items,
            segment_path = self.segment_path.as_deref(),
            "loaded resume projected read phase timing"
        );
    }
}

pub(super) async fn read_loaded_resume_thread(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
    include_latest_run_config: bool,
) -> Option<StoredThread> {
    let mut probe = ResumeReadProbe::start();
    let thread =
        read_loaded_resume_thread_inner(store, thread_id, include_latest_run_config, &mut probe)
            .await;
    probe.emit(thread_id, thread.is_some());
    thread
}

async fn read_loaded_resume_thread_inner(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
    include_latest_run_config: bool,
    probe: &mut ResumeReadProbe,
) -> Option<StoredThread> {
    let path = live_writer::rollout_path(store, thread_id).await.ok()?;
    probe.rollout_path = probe.lap();
    let path = resolve_requested_rollout_path(store, path).ok()?;
    let path = resolve_current_segment_path(&path).await.ok()?;
    probe.resolve_segment = probe.lap();
    if probe.enabled() {
        probe.segment_path = Some(path.display().to_string());
        probe.snapshot_bytes = tokio::fs::metadata(path.as_path())
            .await
            .ok()
            .map(|metadata| metadata.len());
    }
    // One SQLite round trip serves both the run-config decision below and the
    // metadata overlays after the snapshot, so a second read could only observe
    // a different row (and then contradict itself).
    let metadata = timed_sqlite_metadata(store, thread_id).await;
    // Close the metadata lap so the snapshot lap below does not absorb it.
    probe.sqlite_metadata = probe.lap();
    if probe.enabled() {
        probe.sqlite_metadata_calls += 1;
    }
    let persisted_run_config = metadata
        .as_ref()
        .and_then(|metadata| metadata.run_config.clone());
    // The state DB column is the reconciled, authoritative run config for a
    // thread: `thread/read` returns it and stale values are repaired against
    // the live session. Scanning the whole segment backwards for a rollout
    // event would only find a value the caller immediately discards, so skip
    // the tail scan when a persisted run config exists and surface that value
    // instead. Threads without one (legacy rollouts) keep scanning.
    let scan_tail = include_latest_run_config && persisted_run_config.is_none();
    #[cfg(test)]
    if scan_tail {
        store
            .projected_run_config_tail_scans
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    let mut snapshot = RolloutRecorder::load_loaded_resume_snapshot(&path, scan_tail)
        .await
        .ok()?;
    probe.load_snapshot = probe.lap();
    if snapshot.session_meta_line.as_ref()?.meta.id != thread_id {
        return None;
    }
    // Summary fallback may need skills from full items. Leave it to the
    // ordinary reader when this snapshot cannot supply the normal summary.
    snapshot.thread_item.as_ref()?;
    if include_latest_run_config && let Some(run_config) = persisted_run_config {
        // Keep the projected history's shape identical to the tail-scan
        // result: the latest run config is the last item and supersedes any
        // config the head happened to collect.
        snapshot.items.retain(|item| {
            !matches!(
                item,
                RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
            )
        });
        snapshot
            .items
            .push(RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
                ThreadRunConfigUpdatedEvent { run_config },
            )));
    }
    let mut thread = stored_thread_from_snapshot(store, path, snapshot)
        .await
        .ok()?;
    probe.stored_thread = probe.lap();
    if thread.thread_id != thread_id {
        return None;
    }
    if let Some(metadata) = metadata.clone() {
        apply_sqlite_metadata_overlay_to_rollout_thread(&mut thread, metadata);
    }
    let thread = overlay_sqlite_metadata_on_live_history(store, thread, metadata).await;
    probe.overlay = probe.lap();
    // Read after the overlay: the history this projection returns is carried
    // over by the overlay, so sampling it earlier would always log `None`.
    probe.history_items = thread.history.as_ref().map(|history| history.items.len());
    Some(thread)
}

/// Reads the SQLite metadata row and counts the round trip for tests.
async fn timed_sqlite_metadata(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) -> Option<ThreadMetadata> {
    #[cfg(test)]
    store
        .projected_resume_sqlite_reads
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    read_sqlite_metadata(store, thread_id).await
}

async fn overlay_sqlite_metadata_on_live_history(
    store: &LocalThreadStore,
    live_thread: StoredThread,
    metadata: Option<ThreadMetadata>,
) -> StoredThread {
    let Some(metadata) = metadata else {
        return live_thread;
    };
    let mut thread = stored_thread_from_sqlite_metadata_with_forked_from_id(
        store,
        metadata,
        live_thread.forked_from_id,
    )
    .await;
    thread.rollout_path = live_thread.rollout_path;
    thread.archived_at = live_thread.archived_at.or(thread.archived_at);
    thread.history = live_thread.history;
    thread
}

struct VerifiedSqliteHistory {
    items: Vec<RolloutItem>,
    forked_from_id: Option<protocol::ThreadId>,
}

async fn load_verified_sqlite_history(
    path: &std::path::Path,
    thread_id: protocol::ThreadId,
) -> Option<VerifiedSqliteHistory> {
    if matching_rollout_file_name(path, thread_id, path).is_err() {
        return None;
    }
    // SQLite metadata can outlive a moved/recreated rollout path. When history is
    // requested, load one snapshot and verify it still belongs to the requested
    // thread before trusting it as the source replay. This mirrors
    // read_session_meta_line by ignoring non-significant and invalid records:
    // the first SessionMeta/ResponseItem must be the matching SessionMeta.
    let snapshot = RolloutRecorder::load_rollout_snapshot(path).await.ok()?;
    match snapshot.session_meta_line {
        Some(meta_line) if meta_line.meta.id == thread_id => Some(VerifiedSqliteHistory {
            forked_from_id: meta_line.meta.forked_from_id,
            items: snapshot.items,
        }),
        Some(_) | None => None,
    }
}

pub(super) async fn read_thread_by_rollout_path(
    store: &LocalThreadStore,
    rollout_path: std::path::PathBuf,
    include_archived: bool,
    include_history: bool,
) -> ThreadStoreResult<StoredThread> {
    let path = resolve_requested_rollout_path(store, rollout_path)?;
    let path = resolve_current_segment_path(path.as_path())
        .await
        .map_err(|err| ThreadStoreError::InvalidRequest {
            message: format!("failed to resolve rollout path `{}`: {err}", path.display()),
        })?;
    let mut thread = if include_history {
        read_thread_with_history_from_rollout_path(store, path).await?
    } else {
        read_thread_from_rollout_path(store, path).await?
    };
    if !include_archived && thread.archived_at.is_some() {
        return Err(ThreadStoreError::InvalidRequest {
            message: format!("thread {} is archived", thread.thread_id),
        });
    }
    if let Some(metadata) = read_sqlite_metadata(store, thread.thread_id).await {
        apply_sqlite_metadata_overlay_to_rollout_thread(&mut thread, metadata);
    }
    Ok(thread)
}

fn resolve_requested_rollout_path(
    store: &LocalThreadStore,
    rollout_path: std::path::PathBuf,
) -> ThreadStoreResult<std::path::PathBuf> {
    let path = if rollout_path.is_relative() {
        store.config.codex_home.join(rollout_path)
    } else {
        rollout_path
    };
    std::fs::canonicalize(&path).map_err(|err| ThreadStoreError::InvalidRequest {
        message: format!("failed to resolve rollout path `{}`: {err}", path.display()),
    })
}

pub(super) async fn latest_turn_interrupted(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) -> bool {
    interrupted_turn_probe(store, thread_id)
        .await
        .interrupted
}

/// Like [`latest_turn_interrupted`], but also reports whether the verdict
/// was served from the process-local result cache. The verdict itself is
/// identical either way; `cache_hit` only feeds observability.
pub(super) async fn interrupted_turn_probe(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) -> thread_store_api::InterruptedTurnProbe {
    let not_interrupted = thread_store_api::InterruptedTurnProbe {
        interrupted: false,
        cache_hit: false,
    };
    let state_db = store.state_db().await;
    let Ok(Some(path)) = find_thread_path_by_id_str(
        store.config.codex_home.as_path(),
        &thread_id.to_string(),
        state_db.as_deref(),
    )
    .await
    else {
        return not_interrupted;
    };
    let Ok(head) = rollout::resolve_current_segment_path_for_recovery(&path).await else {
        return not_interrupted;
    };
    if !read_session_meta_line(&head)
        .await
        .is_ok_and(|line| line.meta.id == thread_id)
    {
        return not_interrupted;
    }
    // Identify the exact head bytes. A grown or rewritten rollout changes
    // `len`/`mtime`, invalidating any cached verdict so the tail is re-scanned.
    let (modified, len) = match tokio::fs::metadata(&head).await {
        Ok(meta) => (meta.modified().ok(), meta.len()),
        // Without a stable identity we cannot safely cache; fall back to an
        // uncached scan so the verdict stays correct.
        Err(_) => {
            return thread_store_api::InterruptedTurnProbe {
                interrupted: scan_head_for_restart_interruption(head).await,
                cache_hit: false,
            };
        }
    };
    let key = super::RestartRecoveryKey {
        path: head.clone(),
        modified,
        len,
    };
    if let Some(interrupted) = store
        .restart_recovery_cache
        .lock()
        .await
        .get(&key)
    {
        return thread_store_api::InterruptedTurnProbe {
            interrupted,
            cache_hit: true,
        };
    }
    let interrupted = scan_head_for_restart_interruption(head).await;
    store
        .restart_recovery_cache
        .lock()
        .await
        .insert(key, interrupted);
    thread_store_api::InterruptedTurnProbe {
        interrupted,
        cache_hit: false,
    }
}

async fn scan_head_for_restart_interruption(head: PathBuf) -> bool {
    tokio::task::spawn_blocking(move || {
        rollout::latest_turn_was_interrupted(&head)
    })
    .await
    .is_ok_and(|result| result.unwrap_or(false))
}

/// Reads only the events needed for runtime-restart history and the latest
/// run config. Unlike `read_thread`, this never materializes full history.
pub(super) async fn read_restart_history_items(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
) -> ThreadStoreResult<Vec<RolloutItem>> {
    let path = resolve_rollout_path(store, thread_id, /*include_archived*/ true)
        .await?
        .ok_or_else(|| ThreadStoreError::RolloutNotFound { thread_id })?;
    let path = resolve_current_segment_path(path.as_path())
        .await
        .unwrap_or(path);
    RolloutRecorder::load_restart_history_items(&path)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to read restart history for thread {thread_id}: {err}"),
        })
}

async fn resolve_rollout_path(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
    include_archived: bool,
) -> ThreadStoreResult<Option<std::path::PathBuf>> {
    // Set when the live recorder reports a path that is not on disk. The common
    // causes are a brand-new thread whose rollout is not materialized yet, an
    // archive move (including an archive whose live shutdown timed out or a
    // cross-process archive), and an external move/delete. In those cases the
    // file is not under the active sessions root, so searching it would only
    // scan the whole tree for nothing (~68ms on a large install). Skip that
    // active lookup, but still run the archived lookup below so an archived
    // rollout stays reachable.
    //
    // Known tradeoff: if a rotated head went missing while an older active
    // segment still existed, the old active lookup could recover the base
    // segment; that now resolves to "no rollout" instead. Normal rotation does
    // not delete segments, so this is not a path the writer produces on its own.
    let mut live_path_missing = false;
    if let Ok(path) = live_writer::rollout_path(store, thread_id).await {
        let exists = tokio::fs::try_exists(path.as_path()).await.map_err(|err| {
            ThreadStoreError::InvalidRequest {
                message: format!("failed to check rollout path for thread id {thread_id}: {err}"),
            }
        })?;
        if exists {
            if include_archived
                || !rollout_path_is_archived(store.config.codex_home.as_path(), &path)
            {
                return Ok(Some(path));
            }
        } else {
            live_path_missing = true;
        }
    }

    // `!include_archived` cannot reach an archived rollout: the active lookup
    // either missed or was skipped above (the live path is missing, so the
    // file is not under the active sessions root), and archived rollouts are
    // not eligible here. This matches the old behavior of searching and
    // finding nothing.
    #[cfg(test)]
    if !live_path_missing {
        store
            .rollout_path_active_searches
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    Ok(
        find_rollout_path_for_thread(store, thread_id, include_archived, live_path_missing)
            .await?
            .map(|resolved| resolved.path),
    )
}

async fn read_thread_from_rollout_path(
    store: &LocalThreadStore,
    path: std::path::PathBuf,
) -> ThreadStoreResult<StoredThread> {
    let Some(item) = read_thread_item_from_rollout(path.clone()).await else {
        return stored_thread_from_session_meta(store, path).await;
    };
    let archived = rollout_path_is_archived(store.config.codex_home.as_path(), path.as_path());
    // The head scan that produced `item` already read the leading `session_meta`
    // record, which is where `forked_from_id` and the rollout provider come from.
    // Reusing it avoids a second byte-identical scan of the same file.
    stored_thread_from_rollout_item(
        item,
        archived,
        store.config.default_model_provider_id.as_str(),
    )
    .ok_or_else(|| ThreadStoreError::Internal {
        message: format!("failed to read thread id from {}", path.display()),
    })
}

async fn read_thread_with_history_from_rollout_path(
    store: &LocalThreadStore,
    path: std::path::PathBuf,
) -> ThreadStoreResult<StoredThread> {
    let snapshot = RolloutRecorder::load_rollout_snapshot(path.as_path())
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to load thread history {}: {err}", path.display()),
        })?;
    stored_thread_from_snapshot(store, path, snapshot).await
}

async fn stored_thread_from_snapshot(
    store: &LocalThreadStore,
    path: std::path::PathBuf,
    snapshot: rollout::RolloutSnapshot,
) -> ThreadStoreResult<StoredThread> {
    let archived = rollout_path_is_archived(store.config.codex_home.as_path(), path.as_path());
    let mut thread =
        match snapshot.thread_item {
            Some(item) => stored_thread_from_rollout_item(
                item,
                archived,
                store.config.default_model_provider_id.as_str(),
            )
            .ok_or_else(|| ThreadStoreError::Internal {
                message: format!("failed to read thread id from {}", path.display()),
            })?,
            None => {
                let meta_line = snapshot.session_meta_line.clone().ok_or_else(|| {
                    ThreadStoreError::Internal {
                        message: format!("failed to read thread {}", path.display()),
                    }
                })?;
                stored_thread_from_meta_line_with_skills(
                    store,
                    meta_line,
                    path,
                    archived,
                    thread_skills_from_items(&snapshot.items),
                )
            }
        };
    if let Some(meta_line) = snapshot.session_meta_line {
        thread.forked_from_id = meta_line.meta.forked_from_id;
        if let Some(model_provider) = meta_line
            .meta
            .model_provider
            .filter(|provider| !provider.is_empty())
        {
            thread.model_provider = model_provider;
        }
    }
    let thread_id = thread.thread_id;
    thread.history = Some(StoredThreadHistory {
        thread_id,
        items: snapshot.items,
    });
    Ok(thread)
}

pub(super) async fn read_thread_subscriptions(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
    include_archived: bool,
) -> ThreadStoreResult<Option<Vec<PersistedSubscription>>> {
    read_thread_subscriptions_with_history(store, thread_id, include_archived, None).await
}

/// Read the latest subscription snapshot, reusing `history_items` when they
/// provably belong to `thread_id`.
///
/// SQLite stays authoritative: a row with a current-state snapshot (including an
/// explicit empty set) always wins. Only when SQLite has no row do we derive the
/// snapshot from the items, and only when their first `SessionMeta`
/// proves the thread identity. Otherwise we fall back to the rollout scan, which
/// is also what callers without history get.
pub(super) async fn read_thread_subscriptions_with_history(
    store: &LocalThreadStore,
    thread_id: protocol::ThreadId,
    include_archived: bool,
    history_items: Option<&[RolloutItem]>,
) -> ThreadStoreResult<Option<Vec<PersistedSubscription>>> {
    if let Some(runtime) = store.state_db().await {
        let subscriptions = runtime
            .get_thread_subscriptions(thread_id)
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to read thread subscriptions for {thread_id}: {err}"),
            })?;
        if subscriptions.is_some() {
            return Ok(subscriptions);
        }
    }

    if let Some(items) = history_items
        && let Some(subscriptions) = subscriptions_from_owned_history(items, thread_id)
    {
        return Ok(subscriptions);
    }

    let Some(path) = resolve_rollout_path(store, thread_id, include_archived).await? else {
        return Ok(None);
    };
    latest_thread_subscriptions_from_rollout_path_inner(Some(store), path.as_path()).await
}

/// Derive the latest subscription snapshot from loaded replay history.
///
/// The outer `Option` is the ownership proof: `None` means the history has no
/// `SessionMeta`, or its first one names a different thread, so the caller must
/// fall back to a rollout scan. `Some(None)` is an authoritative "this thread has
/// no persisted subscription snapshot", and `Some(Some(..))` is the snapshot —
/// both derived with the rollout crate's shared `latest_subscriptions` semantics.
///
/// Ownership is decided by the **first** `SessionMeta` (matching how
/// `load_verified_sqlite_history` and `read_session_meta_line` identify a
/// rollout), while the snapshot itself is the **last** `SessionMeta` carrying
/// `subscriptions`. Those two are deliberately different questions: the fold
/// inherits `RolloutRecorder::latest_subscriptions`'s existing behavior of not
/// filtering by id, so this function does not add per-item id filtering either.
fn subscriptions_from_owned_history(
    items: &[RolloutItem],
    expected_thread_id: protocol::ThreadId,
) -> Option<Option<Vec<PersistedSubscription>>> {
    let first_session_meta_id = items.iter().find_map(|item| match item {
        RolloutItem::SessionMeta(meta) => Some(meta.meta.id),
        _ => None,
    })?;
    (first_session_meta_id == expected_thread_id)
        .then(|| latest_subscriptions_from_rollout_items(items))
}

/// Scan one rollout file for its latest subscription snapshot, counting the
/// scan against `store`'s test-only counter.
pub(super) async fn latest_thread_subscriptions_from_rollout_path_tracked(
    store: &LocalThreadStore,
    path: &std::path::Path,
) -> ThreadStoreResult<Option<Vec<PersistedSubscription>>> {
    latest_thread_subscriptions_from_rollout_path_inner(Some(store), path).await
}

async fn latest_thread_subscriptions_from_rollout_path_inner(
    store: Option<&LocalThreadStore>,
    path: &std::path::Path,
) -> ThreadStoreResult<Option<Vec<PersistedSubscription>>> {
    #[cfg(test)]
    if let Some(store) = store {
        store
            .subscription_rollout_scans
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(test))]
    let _ = store;
    RolloutRecorder::latest_subscriptions(path)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to load thread history {}: {err}", path.display()),
        })
}

async fn stored_thread_from_session_meta(
    store: &LocalThreadStore,
    path: std::path::PathBuf,
) -> ThreadStoreResult<StoredThread> {
    let meta_line = read_session_meta_line(path.as_path())
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to read thread {}: {err}", path.display()),
        })?;
    let archived = rollout_path_is_archived(store.config.codex_home.as_path(), path.as_path());
    Ok(stored_thread_from_meta_line(store, meta_line, path, archived).await)
}

async fn stored_thread_from_meta_line(
    store: &LocalThreadStore,
    meta_line: SessionMetaLine,
    path: std::path::PathBuf,
    archived: bool,
) -> StoredThread {
    let skills = load_thread_skills_from_rollout(path.as_path())
        .await
        .unwrap_or_default();
    stored_thread_from_meta_line_with_skills(store, meta_line, path, archived, skills)
}

fn stored_thread_from_meta_line_with_skills(
    store: &LocalThreadStore,
    meta_line: SessionMetaLine,
    path: std::path::PathBuf,
    archived: bool,
    skills: Vec<ThreadSkill>,
) -> StoredThread {
    let created_at = parse_rfc3339(&meta_line.meta.timestamp).unwrap_or_else(Utc::now);
    let updated_at = std::fs::metadata(path.as_path())
        .ok()
        .and_then(|meta| meta.modified().ok())
        .map(DateTime::<Utc>::from)
        .unwrap_or(created_at);
    StoredThread {
        thread_id: meta_line.meta.id,
        rollout_path: Some(path),
        forked_from_id: meta_line.meta.forked_from_id,
        preview: String::new(),
        name: None,
        model_provider: meta_line
            .meta
            .model_provider
            .filter(|provider| !provider.is_empty())
            .unwrap_or_else(|| store.config.default_model_provider_id.clone()),
        model: None,
        reasoning_effort: None,
        created_at,
        updated_at,
        archived_at: archived.then_some(updated_at),
        cwd: meta_line.meta.cwd,
        cli_version: meta_line.meta.cli_version,
        source: meta_line.meta.source,
        thread_source: meta_line.meta.thread_source,
        root_thread_mode: meta_line.meta.root_thread_mode,
        // The rollout head has no system-thread fact; the SQLite metadata
        // overlay supplies it on the read/list paths.
        system_thread: None,
        agent_nickname: meta_line.meta.agent_nickname,
        agent_role: meta_line.meta.agent_role,
        // The rollout head has no durable role description/instructions; the
        // SQLite metadata overlay supplies them on the read/list paths.
        agent_role_description: None,
        agent_role_instructions: None,
        applied_base_instructions: meta_line
            .meta
            .base_instructions
            .as_ref()
            .map(|base| base.text.clone())
            .filter(|text| !text.trim().is_empty()),
        agent_path: None,
        git_info: meta_line.git,
        approval_mode: AskForApproval::OnRequest,
        sandbox_policy: SandboxPolicy::new_read_only_policy(),
        // `meta_line` carries no usage snapshot; the SQLite overlay (or the
        // rollout history items) supplies token usage on the read paths.
        token_usage: None,
        first_user_message: None,
        thread_status: None,
        skills,
        history: None,
    }
}

async fn load_thread_skills_from_rollout(
    path: &std::path::Path,
) -> ThreadStoreResult<Vec<ThreadSkill>> {
    let (items, _, _) = RolloutRecorder::load_rollout_items(path)
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to load thread history {}: {err}", path.display()),
        })?;
    Ok(thread_skills_from_items(&items))
}

fn thread_skills_from_items(items: &[RolloutItem]) -> Vec<ThreadSkill> {
    items
        .iter()
        .rev()
        .find_map(|item| match item {
            protocol::protocol::RolloutItem::EventMsg(
                protocol::protocol::EventMsg::ThreadSkillsUpdated(event),
            ) => Some(event.skills.clone()),
            protocol::protocol::RolloutItem::SessionMeta(_)
            | protocol::protocol::RolloutItem::TurnContext(_)
            | protocol::protocol::RolloutItem::ResponseItem(_)
            | protocol::protocol::RolloutItem::Compacted(_)
            | protocol::protocol::RolloutItem::EventMsg(_) => None,
        })
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    /// Write a single-segment rollout whose tail ends in `turn_aborted`
    /// (interrupted) or `task_complete` (not interrupted).
    fn write_restart_rollout(
        home: &std::path::Path,
        thread_id: ThreadId,
        interrupted: bool,
    ) -> std::path::PathBuf {
        let day = home.join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).unwrap();
        let base = day.join(format!("rollout-2025-01-03T12-00-00-{thread_id}.jsonl"));
        let metadata = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z", "type": "session_meta",
            "payload": {"id": thread_id, "timestamp": "2025-01-03T12:00:00Z",
                "cwd": home, "originator": "test", "cli_version": "test", "source": "cli"}
        });
        let tail = if interrupted {
            serde_json::json!({
                "timestamp": "2025-01-03T12:01:00Z", "type": "event_msg",
                "payload": {"type": "turn_aborted", "turn_id": "t1", "reason": "interrupted"}
            })
        } else {
            serde_json::json!({
                "timestamp": "2025-01-03T12:01:00Z", "type": "event_msg",
                "payload": {"type": "task_complete", "turn_id": "t1"}
            })
        };
        std::fs::write(&base, format!("{metadata}\n{tail}\n")).unwrap();
        base
    }

    #[tokio::test]
    async fn restart_recovery_cache_hit_matches_uncached_verdict() {
        for interrupted in [true, false] {
            let home = TempDir::new().expect("temp dir");
            let store = LocalThreadStore::new(test_config(home.path()), None);
            let thread_id = ThreadId::new();
            write_restart_rollout(home.path(), thread_id, interrupted);

            let first = super::interrupted_turn_probe(&store, thread_id).await;
            let second = super::interrupted_turn_probe(&store, thread_id).await;

            assert_eq!(first.interrupted, interrupted);
            assert!(!first.cache_hit, "first probe must be a miss");
            assert_eq!(
                second.interrupted, first.interrupted,
                "hit must return the identical verdict"
            );
            assert!(second.cache_hit, "second probe must hit the cache");
            assert_eq!(
                super::latest_turn_interrupted(&store, thread_id).await,
                interrupted
            );
        }
    }

    #[tokio::test]
    async fn restart_recovery_cache_invalidates_when_rollout_grows() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), None);
        let thread_id = ThreadId::new();
        let path = write_restart_rollout(home.path(), thread_id, /*interrupted*/ false);

        let first = super::interrupted_turn_probe(&store, thread_id).await;
        assert!(!first.interrupted);
        assert!(!first.cache_hit);

        let abort = serde_json::json!({
            "timestamp": "2025-01-03T12:05:00Z", "type": "event_msg",
            "payload": {"type": "turn_aborted", "turn_id": "t2", "reason": "interrupted"}
        });
        let mut existing = std::fs::read_to_string(&path).unwrap();
        existing.push_str(&format!("{abort}\n"));
        std::fs::write(&path, existing).unwrap();

        let second = super::interrupted_turn_probe(&store, thread_id).await;
        assert!(
            second.interrupted,
            "a grown rollout must be re-scanned, not served stale from cache"
        );
        assert!(!second.cache_hit, "changed head identity must miss the cache");
    }

    #[tokio::test]
    async fn restart_provenance_rejects_missing_head() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), None);
        let thread_id = ThreadId::new();
        let day = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).unwrap();
        let name = format!("rollout-2025-01-03T12-00-00-{thread_id}.jsonl");
        let base = day.join(&name);
        let metadata = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z", "type": "session_meta",
            "payload": {"id": thread_id, "timestamp": "2025-01-03T12:00:00Z",
                "cwd": home.path(), "originator": "test", "cli_version": "test", "source": "cli"}
        });
        let abort = serde_json::json!({
            "timestamp": "2025-01-03T12:01:00Z", "type": "event_msg",
            "payload": {"type": "turn_aborted", "turn_id": "old", "reason": "interrupted"}
        });
        std::fs::write(&base, format!("{metadata}\n{abort}\n")).unwrap();
        assert!(super::latest_turn_interrupted(&store, thread_id).await);
        let manifest = serde_json::json!({
            "version": 1, "thread_id": thread_id, "head": "missing.jsonl",
            "segments": [name, "missing.jsonl"], "updated_at": "2025-01-03T12:02:00Z"
        });
        std::fs::write(rollout::segment_manifest_path_for_rollout(&base), manifest.to_string())
            .unwrap();
        assert!(!super::latest_turn_interrupted(&store, thread_id).await);
    }

    #[tokio::test]
    async fn restart_history_read_keeps_only_needed_events() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), None);
        let thread_id = ThreadId::new();
        let day = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).unwrap();
        let base = day.join(format!("rollout-2025-01-03T12-00-00-{thread_id}.jsonl"));
        let lines = [
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z", "type": "session_meta",
                "payload": {"id": thread_id, "timestamp": "2025-01-03T12:00:00Z",
                    "cwd": home.path(), "originator": "test", "cli_version": "test", "source": "cli"}
            }),
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:01Z", "type": "event_msg",
                "payload": {"type": "user_message", "message": "hello"}
            }),
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:02Z", "type": "turn_context",
                "payload": {"cwd": "."}
            }),
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:03Z", "type": "event_msg",
                "payload": {"type": "task_started", "turn_id": "turn-1"}
            }),
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:04Z", "type": "event_msg",
                "payload": {"type": "turn_aborted", "turn_id": "turn-2", "reason": "cancelled"}
            }),
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:05Z", "type": "event_msg",
                "payload": {"type": "turn_aborted", "turn_id": "turn-1",
                    "reason": "interrupted"}
            }),
        ];
        let body = lines
            .iter()
            .map(serde_json::Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        std::fs::write(&base, format!("{body}\n")).unwrap();

        let items = store
            .read_restart_history_items(thread_id)
            .await
            .expect("restart history");
        let projection: Vec<String> = items
            .iter()
            .map(|item| match item {
                RolloutItem::EventMsg(protocol::protocol::EventMsg::UserMessage(event)) => {
                    format!("user_message:{}", event.message)
                }
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnStarted(event)) => {
                    format!("turn_started:{}", event.turn_id)
                }
                RolloutItem::EventMsg(protocol::protocol::EventMsg::TurnAborted(event)) => {
                    format!("turn_aborted:{:?}:{:?}", event.turn_id, event.reason)
                }
                other => format!("unexpected:{other:?}"),
            })
            .collect();
        assert_eq!(
            projection,
            vec![
                "user_message:hello".to_string(),
                "turn_started:turn-1".to_string(),
                "turn_aborted:Some(\"turn-1\"):Interrupted".to_string(),
            ]
        );
    }

    use std::io::Write;
    use std::path::PathBuf;

    use chrono::Utc;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use protocol::protocol::EventMsg;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadLifecycleStatus;
    use protocol::protocol::ThreadLifecycleWaitReason;
    use protocol::protocol::ThreadRunConfig;
    use state::ThreadMetadataBuilder;
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;
    use crate::ResumeThreadParams;
    use crate::ThreadEventPersistenceMode;
    use crate::ThreadPersistenceMetadata;
    use crate::ThreadStore;
    use crate::local::LocalThreadStore;
    use crate::local::test_support::test_config;
    use crate::local::test_support::write_archived_session_file;
    use crate::local::test_support::write_directory_session_file;
    use crate::local::test_support::write_flat_segmented_session_file;
    use crate::local::test_support::write_session_file;
    use crate::local::test_support::write_session_file_with_fork;

    fn run_config(model: &str) -> ThreadRunConfig {
        ThreadRunConfig {
            model: model.to_string(),
            model_provider: "test-provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        }
    }

    fn append_run_config_line(path: &std::path::Path, model: &str) {
        use std::io::Write as _;
        let line = serde_json::json!({
            "timestamp": "2025-01-03T12:05:00Z",
            "type": "event_msg",
            "payload": {
                "type": "thread_run_config_updated",
                "runConfig": run_config(model),
            },
        });
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .expect("open rollout for append");
        writeln!(file, "{line}").expect("append run config line");
        file.flush().expect("flush run config line");
    }

    fn latest_run_config(thread: &crate::StoredThread) -> Option<ThreadRunConfig> {
        thread
            .history
            .as_ref()?
            .items
            .iter()
            .rev()
            .find_map(|item| match item {
                RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(event)) => {
                    Some(event.run_config.clone())
                }
                _ => None,
            })
    }

    fn thread_metadata() -> ThreadPersistenceMetadata {
        ThreadPersistenceMetadata {
            cwd: Some(std::env::current_dir().expect("cwd")),
            model_provider: "test-provider".to_string(),
            memory_mode: protocol::protocol::ThreadMemoryMode::Enabled,
            root_agent_role: None,
            root_agent_role_description: None,
            root_agent_role_instructions: None,
            root_agent_path: None,
            root_thread_mode: None,
        }
    }

    /// `thread/read`'s projected read must not pay for the backward tail scan
    /// when the state DB already holds the reconciled run config: that column
    /// is what the caller returns, so a scanned rollout value would be
    /// discarded anyway.
    #[tokio::test]
    async fn projected_read_skips_tail_scan_when_state_db_has_run_config() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(701);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db");
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        let mut metadata = builder.build(&config.default_model_provider_id);
        metadata.run_config = Some(run_config("db-model"));
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("upsert thread");
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path.clone()),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        // The rollout tail names a different config; the DB value must win and
        // the scan must not run.
        append_run_config_line(&rollout_path, "rollout-model");
        store
            .projected_run_config_tail_scans
            .store(0, std::sync::atomic::Ordering::Relaxed);
        let thread = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
            .await
            .expect("projected read");
        assert_eq!(
            latest_run_config(&thread).map(|config| config.model),
            Some("db-model".to_string()),
            "the persisted run config must be returned, not the rollout tail"
        );
        assert_eq!(
            store
                .projected_run_config_tail_scans
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "a persisted run config must skip the backward tail scan"
        );
    }

    /// Without a persisted run config the projected read keeps its contract:
    /// it scans the tail and returns the newest rollout run config, and a
    /// thread with none still returns no run config.
    #[tokio::test]
    async fn projected_read_scans_tail_only_without_persisted_run_config() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let store = LocalThreadStore::new(config.clone(), /*state_db*/ None);
        let uuid = Uuid::from_u128(702);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(rollout_path.clone()),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        let none = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
            .await
            .expect("projected read without any run config");
        assert_eq!(
            latest_run_config(&none),
            None,
            "a thread with no run config must keep returning none"
        );
        assert_eq!(
            store
                .projected_run_config_tail_scans
                .load(std::sync::atomic::Ordering::Relaxed),
            1,
            "no persisted run config means the tail scan still runs"
        );

        append_run_config_line(&rollout_path, "tail-latest");
        let found = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
            .await
            .expect("projected read after a new run config");
        assert_eq!(
            latest_run_config(&found).map(|config| config.model),
            Some("tail-latest".to_string()),
            "a newly appended run config must still be returned"
        );
    }

    /// After compaction the head segment is a new file; the projected read
    /// must still return the persisted run config without scanning that
    /// segment's tail.
    #[tokio::test]
    async fn projected_read_returns_persisted_run_config_after_segment_rollover() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(703);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let (base_path, head_path) = write_flat_segmented_session_file(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            uuid,
            "segmented thread",
        )
        .expect("segmented session");
        append_run_config_line(&head_path, "head-rollout-model");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db");
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            base_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        let mut metadata = builder.build(&config.default_model_provider_id);
        metadata.run_config = Some(run_config("db-segmented-model"));
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("upsert thread");
        let store = LocalThreadStore::new(config, Some(runtime));
        store
            .resume_thread(ResumeThreadParams {
                thread_id,
                rollout_path: Some(base_path),
                history: Some(Vec::new()),
                include_archived: true,
                metadata: thread_metadata(),
                event_persistence_mode: ThreadEventPersistenceMode::Limited,
            })
            .await
            .expect("resume live thread");

        let thread = store
            .read_loaded_resume_thread(thread_id, /*include_latest_run_config*/ true)
            .await
            .expect("projected read on the head segment");
        let canonical_head = std::fs::canonicalize(&head_path).expect("canonical head");
        assert_eq!(
            thread.rollout_path.as_deref(),
            Some(canonical_head.as_path()),
            "the projected read must resolve the compacted head segment"
        );
        assert_eq!(
            latest_run_config(&thread).map(|config| config.model),
            Some("db-segmented-model".to_string()),
            "the persisted run config must survive a segment rollover"
        );
    }

    #[tokio::test]
    async fn known_live_lifecycle_writer_miss_repairs_missing_metadata() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(942);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("thread id");
        let path = write_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        assert!(runtime.get_thread(thread_id).await.expect("lookup").is_none());
        store.read_for_known_live_lifecycle(thread_id).await;
        assert_eq!(
            runtime.get_thread(thread_id).await.expect("lookup").expect("repaired row").rollout_path,
            path,
        );
    }

    #[tokio::test]
    async fn verified_sqlite_history_uses_leading_significant_session_meta() {
        let home = TempDir::new().expect("temp dir");
        let uuid = Uuid::from_u128(203);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let parent_uuid = Uuid::from_u128(202);
        let parent_thread_id =
            ThreadId::from_string(&parent_uuid.to_string()).expect("valid parent thread id");
        let rollout_path = home
            .path()
            .join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        writeln!(file, "invalid json").expect("write invalid line");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "event_msg",
                "payload": {
                    "type": "user_message",
                    "message": "before metadata",
                    "kind": "plain"
                }
            })
        )
        .expect("write event");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "session_meta",
                "payload": {
                    "id": uuid,
                    "timestamp": "2025-01-03T12:00:00Z",
                    "cwd": home.path(),
                    "originator": "test_originator",
                    "cli_version": "test_version",
                    "source": "cli",
                    "model_provider": "test-provider",
                    "forked_from_id": parent_uuid
                }
            })
        )
        .expect("write session meta");

        let history = load_verified_sqlite_history(&rollout_path, thread_id)
            .await
            .expect("history should validate");

        assert_eq!(history.items.len(), 2);
        assert_eq!(history.forked_from_id, Some(parent_thread_id));
        assert!(matches!(history.items[0], RolloutItem::EventMsg(_)));
        assert!(matches!(history.items[1], RolloutItem::SessionMeta(_)));
    }

    #[tokio::test]
    async fn verified_sqlite_history_rejects_response_before_session_meta() {
        let home = TempDir::new().expect("temp dir");
        let uuid = Uuid::from_u128(204);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = home
            .path()
            .join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "response_item",
                "payload": {
                    "type": "message",
                    "role": "assistant",
                    "content": [{
                        "type": "output_text",
                        "text": "before metadata"
                    }]
                }
            })
        )
        .expect("write response");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "session_meta",
                "payload": {
                    "id": uuid,
                    "timestamp": "2025-01-03T12:00:00Z",
                    "cwd": home.path(),
                    "originator": "test_originator",
                    "cli_version": "test_version",
                    "source": "cli",
                    "model_provider": "test-provider"
                }
            })
        )
        .expect("write session meta");

        assert!(
            load_verified_sqlite_history(&rollout_path, thread_id)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn history_snapshot_uses_leading_meta_when_bounded_summary_exhausts() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(205);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day_dir = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("sessions dir");
        let rollout_path = day_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        for _ in 0..10 {
            writeln!(file, "invalid json").expect("write invalid line");
        }
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "event_msg",
                "payload": {
                    "type": "user_message",
                    "message": "outside bounded summary",
                    "kind": "plain"
                }
            })
        )
        .expect("write event");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "session_meta",
                "payload": {
                    "id": uuid,
                    "timestamp": "2025-01-03T12:00:00Z",
                    "cwd": home.path(),
                    "originator": "test_originator",
                    "cli_version": "test_version",
                    "source": "cli",
                    "model_provider": "test-provider"
                }
            })
        )
        .expect("write session meta");
        writeln!(
            file,
            "{}",
            serde_json::json!({
                "timestamp": "2025-01-03T12:00:00Z",
                "type": "event_msg",
                "payload": {
                    "type": "thread_skills_updated",
                    "skills": [{
                        "name": "snapshot-skill",
                        "path": "/tmp/snapshot-skill/SKILL.md",
                        "kind": "all"
                    }]
                }
            })
        )
        .expect("write skills");
        drop(file);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read thread history");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.preview, "");
        assert_eq!(thread.skills.len(), 1);
        assert_eq!(thread.skills[0].name, "snapshot-skill");
        assert!(thread.history.expect("history").items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event))
                    if event.message == "outside bounded summary"
            )
        }));
    }

    #[tokio::test]
    async fn read_thread_returns_active_rollout_summary() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(205);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let active_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(active_path));
        assert_eq!(thread.archived_at, None);
        assert_eq!(thread.preview, "Hello from user");
        assert_eq!(
            thread.history.expect("history should load").thread_id,
            thread_id
        );
    }

    #[tokio::test]
    async fn read_thread_returns_rollout_path_summary() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(211);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let active_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let relative_path = active_path
            .strip_prefix(home.path())
            .expect("path should be under codex home")
            .to_path_buf();

        let thread = store
            .read_thread_by_rollout_path(
                relative_path,
                /*include_archived*/ false,
                /*include_history*/ false,
            )
            .await
            .expect("read thread by rollout path");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(
            thread.rollout_path,
            Some(std::fs::canonicalize(active_path).expect("canonical path"))
        );
        assert_eq!(thread.preview, "Hello from user");
    }

    #[tokio::test]
    async fn read_thread_by_rollout_path_resolves_directory_container_to_head() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(212);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let base_path = write_directory_session_file(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            uuid,
            "Directory direct read",
        )
        .expect("directory session");
        let container_path = base_path.parent().expect("container").to_path_buf();
        let relative_container = container_path
            .strip_prefix(home.path())
            .expect("path should be under codex home")
            .to_path_buf();

        let thread = store
            .read_thread_by_rollout_path(
                relative_container,
                /*include_archived*/ false,
                /*include_history*/ false,
            )
            .await
            .expect("read thread by directory rollout path");

        assert_eq!(thread.thread_id, thread_id);
        let canonical_container =
            std::fs::canonicalize(container_path).expect("canonical container");
        assert_eq!(
            thread.rollout_path,
            Some(canonical_container.join("compact-000001.jsonl"))
        );
        assert_eq!(thread.preview, "Directory direct read");
        assert_eq!(
            thread.first_user_message.as_deref(),
            Some("Directory direct read")
        );
    }

    #[tokio::test]
    async fn read_thread_by_rollout_path_resolves_base_segment_to_head() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(213);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let base_path = write_directory_session_file(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            uuid,
            "Base segment direct read",
        )
        .expect("directory session");
        let relative_base = base_path
            .strip_prefix(home.path())
            .expect("path should be under codex home")
            .to_path_buf();

        let thread = store
            .read_thread_by_rollout_path(
                relative_base,
                /*include_archived*/ false,
                /*include_history*/ true,
            )
            .await
            .expect("read thread by base segment rollout path");

        assert_eq!(thread.thread_id, thread_id);
        let canonical_container = std::fs::canonicalize(base_path.parent().expect("container"))
            .expect("canonical container");
        assert_eq!(
            thread.rollout_path,
            Some(canonical_container.join("compact-000001.jsonl"))
        );
        assert_eq!(thread.preview, "Base segment direct read");
        let history = thread.history.expect("history should load");
        assert!(history.items.iter().any(|item| {
            matches!(
                item,
                RolloutItem::EventMsg(EventMsg::UserMessage(event))
                    if event.message == "Base segment direct read"
            )
        }));
    }

    #[tokio::test]
    async fn read_thread_by_rollout_path_prefers_sqlite_git_info() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(223);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let active_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            active_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.agent_nickname = Some("atlas".to_string());
        builder.agent_role = Some("explorer".to_string());
        builder.git_branch = Some("sqlite-branch".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = "SQLite title".to_string();
        metadata.title_initialized = true;
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread_by_rollout_path(
                active_path,
                /*include_archived*/ false,
                /*include_history*/ false,
            )
            .await
            .expect("read thread by rollout path");

        let git_info = thread.git_info.expect("git info should be present");
        assert_eq!(thread.name.as_deref(), Some("SQLite title"));
        assert_eq!(git_info.branch.as_deref(), Some("sqlite-branch"));
        assert_eq!(
            git_info.commit_hash.as_ref().map(|sha| sha.0.as_str()),
            Some("abcdef")
        );
        assert_eq!(
            git_info.repository_url.as_deref(),
            Some("https://example.com/repo.git")
        );
        assert_eq!(thread.agent_nickname.as_deref(), Some("atlas"));
        assert_eq!(thread.agent_role.as_deref(), Some("explorer"));
    }

    #[tokio::test]
    async fn read_thread_preserves_sqlite_thread_status_when_using_rollout_summary() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(224);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        let metadata = builder.build(config.default_model_provider_id.as_str());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        let status = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::EventSubscription,
        };
        runtime
            .set_thread_status(thread_id, Some(&status))
            .await
            .expect("thread status should persist");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.preview, "Hello from user");
        assert_eq!(thread.thread_status, Some(status));
    }

    #[tokio::test]
    async fn read_thread_returns_archived_rollout_when_requested() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(207);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("archived session file");

        let active_only_err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect_err("active-only read should fail for archived rollout");
        assert!(matches!(
            active_only_err,
            ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            } if missing_thread_id == thread_id
        ));

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect("read archived thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(archived_path));
        assert!(thread.archived_at.is_some());
        assert_eq!(thread.preview, "Archived user message");
        assert!(thread.history.is_none());
    }

    #[tokio::test]
    async fn read_thread_prefers_active_rollout_over_archived() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(208);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let active_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        write_archived_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("archived session file");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.rollout_path, Some(active_path));
        assert_eq!(thread.archived_at, None);
        assert_eq!(thread.preview, "Hello from user");
    }

    #[tokio::test]
    async fn read_thread_returns_forked_from_id() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(209);
        let parent_uuid = Uuid::from_u128(210);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let parent_thread_id =
            ThreadId::from_string(&parent_uuid.to_string()).expect("valid parent thread id");
        write_session_file_with_fork(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            uuid,
            "Forked user message",
            Some("test-provider"),
            Some(parent_uuid),
        )
        .expect("forked session file");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.forked_from_id, Some(parent_thread_id));
    }

    #[tokio::test]
    async fn read_thread_applies_sqlite_thread_name() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(212);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = "Saved title".to_string();
        metadata.first_user_message = Some("Hello from user".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.name, Some("Saved title".to_string()));
    }

    /// The metadata-only read must scan the head once, not twice.
    ///
    /// `forked_from_id` comes from the same `SessionMetaLine` the rollout
    /// summary already read. Comparing only the returned fields cannot detect a
    /// regression, because both scans produce the same value; the scan counter
    /// makes the redundant work visible.
    #[tokio::test]
    async fn metadata_only_read_scans_the_head_once() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(231);
        let parent_uuid = Uuid::from_u128(232);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let parent_thread_id =
            ThreadId::from_string(&parent_uuid.to_string()).expect("valid parent thread id");
        let rollout_path = write_session_file_with_fork(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-02-00",
            uuid,
            "Forked user message",
            Some("test-provider"),
            Some(parent_uuid),
        )
        .expect("forked session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        runtime
            .upsert_thread(&builder.build(config.default_model_provider_id.as_str()))
            .await
            .expect("state db upsert should succeed");
        store
            .session_meta_line_scans
            .store(0, std::sync::atomic::Ordering::Relaxed);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(
            thread.forked_from_id,
            Some(parent_thread_id),
            "reusing the summary's scan must not lose the forked-from id"
        );
        assert_eq!(
            store
                .session_meta_line_scans
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "the rollout summary's head scan already carries forked_from_id, \
             so the metadata projection must not scan the head again"
        );
    }

    /// The reused `forked_from_id` must survive when the summary is unusable.
    ///
    /// This is the branch where the metadata thread is returned as-is, so a
    /// regression that dropped the rollout's value (or fell back to scanning)
    /// would only show up here. The rollout has no user message, so its preview
    /// is empty and the SQLite row wins the projection; the test also pins that
    /// SQLite preview and that no fallback scan ran.
    #[tokio::test]
    async fn metadata_only_read_keeps_forked_id_when_summary_is_unusable() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(241);
        let parent_uuid = Uuid::from_u128(242);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let parent_thread_id =
            ThreadId::from_string(&parent_uuid.to_string()).expect("valid parent thread id");
        let day_dir = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("day dir");
        let rollout_path = day_dir.join(format!("rollout-2025-01-03T12-03-00-{uuid}.jsonl"));
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:03:00Z",
            "type": "session_meta",
            "payload": {
                "id": uuid,
                "forked_from_id": parent_uuid,
                "timestamp": "2025-01-03T12:03:00Z",
                "cwd": home.path(),
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "test-provider",
            },
        });
        let context = serde_json::json!({
            "timestamp": "2025-01-03T12:03:01Z",
            "type": "turn_context",
            "payload": {"cwd": "."},
        });
        std::fs::write(&rollout_path, format!("{meta}\n{context}\n")).expect("rollout file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.preview = Some("sqlite preview".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        store
            .session_meta_line_scans
            .store(0, std::sync::atomic::Ordering::Relaxed);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(
            thread.forked_from_id,
            Some(parent_thread_id),
            "the unusable-summary branch must still carry the rollout's forked-from id"
        );
        assert_eq!(
            thread.preview, "sqlite preview",
            "an empty rollout preview must not replace the SQLite preview"
        );
        assert_eq!(
            store
                .session_meta_line_scans
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "the rollout read already scanned the head, so no fallback scan is needed"
        );
    }

    /// Writes a modern-style rollout: `session_meta`, then `pad_lines` large
    /// `turn_context` lines, then (optionally) a `response_item` role=user
    /// message. Modern rollouts never write a legacy `event_msg user_message`,
    /// so a preview probe over the head window must find no marker.
    fn write_modern_rollout(
        root: &std::path::Path,
        uuid: Uuid,
        pad_lines: usize,
        pad_bytes: usize,
        include_response_user: bool,
    ) -> std::path::PathBuf {
        let day = root.join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).unwrap();
        let path = day.join(format!("rollout-2025-01-03T12-04-00-{uuid}.jsonl"));
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:04:00Z", "type": "session_meta",
            "payload": {"id": uuid, "timestamp": "2025-01-03T12:04:00Z",
                "cwd": root, "originator": "test", "cli_version": "test", "source": "cli"}
        });
        let mut lines = vec![meta.to_string()];
        for _ in 0..pad_lines {
            let ctx = serde_json::json!({
                "timestamp": "2025-01-03T12:04:01Z", "type": "turn_context",
                "payload": {"cwd": ".", "pad": "x".repeat(pad_bytes)}
            });
            lines.push(ctx.to_string());
        }
        if include_response_user {
            let user = serde_json::json!({
                "timestamp": "2025-01-03T12:04:02Z", "type": "response_item",
                "payload": {"type": "message", "role": "user",
                    "content": [{"type": "input_text", "text": "real first user message"}]}
            });
            lines.push(user.to_string());
        }
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
        path
    }

    /// A modern rollout with no legacy `event_msg user_message` must skip the
    /// full head scan entirely, and return exactly the SQLite projection (the
    /// same value the scan would have been discarded in favor of).
    #[tokio::test]
    async fn metadata_only_read_skips_full_scan_for_preview_free_modern_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(251);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        // Far past the 210-line / 6MB window, so the old path would pay the full scan.
        let rollout_path = write_modern_rollout(home.path(), uuid, 400, 8 * 1024, true);
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.preview = Some("sqlite real preview".to_string());
        runtime.upsert_thread(&metadata).await.expect("upsert");
        store
            .metadata_only_full_head_reads
            .store(0, std::sync::atomic::Ordering::Relaxed);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(
            thread.preview, "sqlite real preview",
            "the SQLite preview must be used verbatim"
        );
        assert_eq!(
            store
                .metadata_only_full_head_reads
                .load(std::sync::atomic::Ordering::Relaxed),
            0,
            "a preview-free head must skip the full rollout scan"
        );
    }

    /// Reverse guard for the probe's failure direction: a preview that exists
    /// only in a *non-canonical* (spaced, reordered) `event_msg` line must still
    /// be found. The probe matches the bare discriminator, so it must not miss
    /// `{ "type": "user_message" }`; the full scan then supplies the preview.
    #[tokio::test]
    async fn metadata_only_read_keeps_preview_from_spaced_event_msg_line() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(252);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day).unwrap();
        let rollout_path = day.join(format!("rollout-2025-01-03T12-05-00-{uuid}.jsonl"));
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:05:00Z", "type": "session_meta",
            "payload": {"id": uuid, "timestamp": "2025-01-03T12:05:00Z",
                "cwd": home.path(), "originator": "test", "cli_version": "test", "source": "cli"}
        });
        // Spaced + reordered envelope: a compact `"type":"user_message"` probe
        // would miss this, so the bare-discriminator probe is what keeps it.
        let spaced_user = r#"{ "timestamp": "2025-01-03T12:05:01Z", "payload": { "message": "spaced head message", "kind": "plain", "type": "user_message" }, "type": "event_msg" }"#;
        std::fs::write(
            &rollout_path,
            format!("{meta}\n{spaced_user}\n"),
        )
        .unwrap();
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        // A stale SQLite preview must NOT mask the rollout's spaced preview:
        // the probe hit forces the full scan, whose usable preview wins.
        metadata.preview = Some("stale sqlite preview".to_string());
        runtime.upsert_thread(&metadata).await.expect("upsert");
        store
            .metadata_only_full_head_reads
            .store(0, std::sync::atomic::Ordering::Relaxed);

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(
            thread.preview, "spaced head message",
            "a spaced event_msg user_message must be detected by the probe and \
             surfaced by the full scan"
        );
        assert_eq!(
            store
                .metadata_only_full_head_reads
                .load(std::sync::atomic::Ordering::Relaxed),
            1,
            "a probe hit must run the full scan"
        );
    }

    /// Reverse guard: force the probe negative on a rollout that *does* carry a
    /// preview. The preview must be lost — proving the fast path is load-bearing
    /// and that an under-reporting probe would be caught here, not silently.
    #[tokio::test]
    async fn metadata_only_read_forced_probe_negative_loses_legacy_preview() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(253);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-06-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.preview = Some("stale sqlite preview".to_string());
        runtime.upsert_thread(&metadata).await.expect("upsert");

        store
            .force_preview_probe_negative
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");
        store
            .force_preview_probe_negative
            .store(false, std::sync::atomic::Ordering::Relaxed);

        assert_eq!(
            thread.preview, "stale sqlite preview",
            "with the probe forced negative the real rollout preview \
             ('Hello from user') must be dropped, proving the fast path is \
             load-bearing and this guard would catch a silently under-reporting probe"
        );
    }

    #[tokio::test]
    async fn read_thread_projects_initialized_title_equal_to_preview() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(225);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-01-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let title = "Hello from user";
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        builder.root_thread_mode = Some(protocol::protocol::RootThreadMode::Chat);
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = title.to_string();
        metadata.preview = Some(title.to_string());
        metadata.first_user_message = Some(title.to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");
        assert!(
            runtime
                .set_thread_title_if_absent(thread_id, title)
                .await
                .expect("initial title should be durably initialized")
        );

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.preview, title);
        assert_eq!(thread.name.as_deref(), Some(title));
    }

    #[tokio::test]
    async fn read_thread_preserves_rollout_cwd_when_sqlite_metadata_exists() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let uuid = Uuid::from_u128(224);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day_dir = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("sessions dir");
        let rollout_path = day_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        let rollout_cwd = PathBuf::from("/");
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": uuid,
                "timestamp": "2025-01-03T12:00:00Z",
                "cwd": rollout_cwd,
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "rollout-provider"
            },
        });
        writeln!(file, "{meta}").expect("write session meta");
        let user_event = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "event_msg",
            "payload": {
                "type": "user_message",
                "message": "Hello from rollout",
                "kind": "plain",
            },
        });
        writeln!(file, "{user_event}").expect("write user event");

        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().join("sqlite-workspace");
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = "Saved title".to_string();
        metadata.first_user_message = Some("Hello from sqlite".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "Hello from rollout");
        assert_eq!(thread.name, Some("Saved title".to_string()));
        assert_eq!(thread.model_provider, "rollout-provider");
        assert_eq!(thread.cwd, rollout_cwd);
    }

    #[tokio::test]
    async fn read_thread_without_state_db_has_no_title() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(213);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        // Titles live only in SQLite; without it there is no title source.
        assert_eq!(thread.name, None);
    }

    #[tokio::test]
    async fn read_thread_uses_sqlite_metadata_for_rollout_without_user_preview() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(217);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day_dir = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("sessions dir");
        let rollout_path = day_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12-00-00",
            "type": "session_meta",
            "payload": {
                "id": uuid,
                "timestamp": "2025-01-03T12-00-00",
                "cwd": home.path(),
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "rollout-provider"
            },
        });
        writeln!(file, "{meta}").expect("write session meta");

        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some("sqlite-provider".to_string());
        builder.cwd = home.path().join("workspace");
        builder.cli_version = Some("sqlite-cli".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = "Command-only thread".to_string();
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "");
        assert_eq!(thread.name.as_deref(), Some("Command-only thread"));
        assert_eq!(thread.model_provider, "sqlite-provider");
        assert_eq!(thread.cwd, home.path().join("workspace"));
        assert_eq!(thread.cli_version, "sqlite-cli");
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert_eq!(history.items.len(), 1);
    }

    #[tokio::test]
    async fn read_thread_falls_back_to_rollout_search_when_sqlite_path_is_stale() {
        let home = TempDir::new().expect("temp dir");
        let external = TempDir::new().expect("external temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(220);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let stale_path = external.path().join("missing-rollout.jsonl");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            stale_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some("stale-sqlite-provider".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.first_user_message = Some("stale sqlite preview".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "Hello from user");
        assert_eq!(thread.model_provider, config.default_model_provider_id);
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert_eq!(history.items.len(), 2);
    }

    #[tokio::test]
    async fn read_thread_falls_back_when_sqlite_path_points_to_another_thread() {
        let home = TempDir::new().expect("temp dir");
        let external = TempDir::new().expect("external temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(221);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let other_uuid = Uuid::from_u128(222);
        let stale_path = write_session_file(external.path(), "2025-01-04T12-00-00", other_uuid)
            .expect("other session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, stale_path, Utc::now(), SessionSource::Cli);
        builder.model_provider = Some("wrong-sqlite-provider".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.first_user_message = Some("wrong sqlite preview".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "Hello from user");
        assert_eq!(thread.model_provider, config.default_model_provider_id);
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert_eq!(history.items.len(), 2);
    }

    #[tokio::test]
    async fn read_thread_uses_session_meta_for_rollout_without_user_preview_or_sqlite_metadata() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(218);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let day_dir = home.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("sessions dir");
        let rollout_path = day_dir.join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let mut file = std::fs::File::create(&rollout_path).expect("session file");
        let meta = serde_json::json!({
            "timestamp": "2025-01-03T12:00:00Z",
            "type": "session_meta",
            "payload": {
                "id": uuid,
                "timestamp": "2025-01-03T12:00:00Z",
                "cwd": home.path(),
                "originator": "test_originator",
                "cli_version": "test_version",
                "source": "cli",
                "model_provider": "rollout-provider"
            },
        });
        writeln!(file, "{meta}").expect("write session meta");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "");
        assert_eq!(thread.name, None);
        assert_eq!(thread.model_provider, "rollout-provider");
        assert_eq!(
            thread.created_at,
            parse_rfc3339("2025-01-03T12:00:00Z").unwrap()
        );
        assert!(thread.updated_at >= thread.created_at);
        assert_eq!(thread.archived_at, None);
        assert_eq!(thread.cwd, home.path());
        assert_eq!(thread.cli_version, "test_version");
        assert_eq!(thread.source, SessionSource::Cli);
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert_eq!(history.items.len(), 1);
    }

    #[tokio::test]
    async fn read_thread_falls_back_to_sqlite_summary() {
        let home = TempDir::new().expect("temp dir");
        let external = TempDir::new().expect("external temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(214);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = external
            .path()
            .join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            rollout_path.clone(),
            Utc::now(),
            SessionSource::Exec,
        );
        builder.model_provider = Some("sqlite-provider".to_string());
        builder.cwd = external.path().join("workspace");
        builder.cli_version = Some("sqlite-cli".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.preview = Some("optimize the benchmark".to_string());
        metadata.first_user_message = Some("next normal prompt".to_string());
        metadata.title = "next normal prompt".to_string();
        metadata.model = Some("sqlite-model".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect("read thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(rollout_path));
        assert_eq!(thread.preview, "optimize the benchmark");
        assert_eq!(
            thread.first_user_message.as_deref(),
            Some("next normal prompt")
        );
        assert_eq!(thread.name, None);
        assert_eq!(thread.model_provider, "sqlite-provider");
        assert_eq!(thread.model.as_deref(), Some("sqlite-model"));
        assert_eq!(thread.cwd, external.path().join("workspace"));
        assert_eq!(thread.cli_version, "sqlite-cli");
        assert_eq!(thread.source, SessionSource::Exec);
        assert_eq!(thread.archived_at, None);
        assert!(thread.history.is_none());
    }

    #[tokio::test]
    async fn read_thread_sqlite_fallback_respects_include_archived() {
        let home = TempDir::new().expect("temp dir");
        let external = TempDir::new().expect("external temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(216);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = external
            .path()
            .join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, rollout_path, Utc::now(), SessionSource::Cli);
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        builder.archived_at = Some(Utc::now());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.first_user_message = Some("Archived SQLite preview".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let active_only_err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect_err("active-only read should fail for archived metadata");
        assert!(matches!(
            active_only_err,
            ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            } if missing_thread_id == thread_id
        ));

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect("read archived thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.preview, "Archived SQLite preview");
        assert!(thread.archived_at.is_some());
    }

    #[tokio::test]
    async fn read_thread_sqlite_fallback_loads_archived_history() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(219);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let archived_path = write_archived_session_file(home.path(), "2025-01-03T12-00-00", uuid)
            .expect("archived session file");
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            archived_path.clone(),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.archived_at = Some(Utc::now());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.first_user_message = Some("Archived SQLite preview".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let thread = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: true,
            })
            .await
            .expect("read archived thread");

        assert_eq!(thread.thread_id, thread_id);
        assert_eq!(thread.rollout_path, Some(archived_path));
        assert_eq!(thread.preview, "Archived SQLite preview");
        assert!(thread.archived_at.is_some());
        let history = thread.history.expect("history should load");
        assert_eq!(history.thread_id, thread_id);
        assert_eq!(history.items.len(), 2);
    }

    #[tokio::test]
    async fn read_thread_fails_without_rollout() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(206);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");

        let err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: false,
            })
            .await
            .expect_err("read should fail without rollout");

        assert!(matches!(
            err,
            ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            } if missing_thread_id == thread_id
        ));
    }

    #[tokio::test]
    async fn read_archived_thread_with_missing_rollout_rejects_stale_active() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(207);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let missing_path = home
            .path()
            .join(rollout_api::ARCHIVED_SESSIONS_SUBDIR)
            .join(format!("rollout-2025-01-03T12-00-00-{uuid}.jsonl"));
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder =
            ThreadMetadataBuilder::new(thread_id, missing_path, Utc::now(), SessionSource::Cli);
        builder.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&builder.build(&config.default_model_provider_id))
            .await
            .expect("state db upsert should succeed");
        runtime
            .set_thread_status(
                thread_id,
                Some(&protocol::protocol::ThreadLifecycleStatus::Active {
                    active_flags: vec![protocol::protocol::ThreadLifecycleActiveFlag::Running],
                }),
            )
            .await
            .expect("stale active status should persist");

        let err = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: true,
                include_history: false,
            })
            .await
            .expect_err("stale archived active must not be projected");

        let ThreadStoreError::InvalidRequest { message } = err else {
            panic!("expected invalid request error");
        };
        assert!(
            message.contains("stored lifecycle is stale"),
            "unexpected message: {message}"
        );
    }

    fn subscription_snapshot_for(thread_id: ThreadId) -> Vec<PersistedSubscription> {
        vec![PersistedSubscription::EventCommand {
            subscription_id: format!("sub-{thread_id}"),
            command: "tail -f log".to_string(),
            cwd: None,
            label: None,
        }]
    }

    async fn append_subscriptions_to_rollout(
        path: &std::path::Path,
        thread_id: ThreadId,
        subscriptions: Vec<PersistedSubscription>,
    ) {
        let mut meta = read_session_meta_line(path)
            .await
            .expect("rollout should have session metadata");
        assert_eq!(meta.meta.id, thread_id);
        meta.meta.subscriptions = Some(subscriptions);
        rollout::append_rollout_item_to_path(path, &RolloutItem::SessionMeta(meta))
            .await
            .expect("append subscription snapshot");
    }

    #[tokio::test]
    async fn history_subscriptions_skip_rollout_scan_when_history_is_proven() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(401);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path = write_session_file(home.path(), "2025-01-03T20-00-00", uuid)
            .expect("session file");
        let expected = subscription_snapshot_for(thread_id);
        append_subscriptions_to_rollout(path.as_path(), thread_id, expected.clone()).await;

        let history = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read history")
            .history
            .expect("history should be present");

        let scans = &store.subscription_rollout_scans;
        let ordering = std::sync::atomic::Ordering::Relaxed;
        assert_eq!(scans.load(ordering), 0);

        let from_history = store
            .read_thread_subscriptions_with_history(thread_id, false, Some(history.items.as_slice()))
            .await
            .expect("subscriptions from history");
        assert_eq!(from_history, Some(expected.clone()));
        assert_eq!(
            scans.load(ordering),
            0,
            "loaded history must not trigger a rollout rescan"
        );

        let without_history = store
            .read_thread_subscriptions_with_history(thread_id, false, None)
            .await
            .expect("subscriptions without history");
        assert_eq!(without_history, Some(expected));
        assert_eq!(
            scans.load(ordering),
            1,
            "a caller without history still falls back to the rollout scan"
        );

        // `include_turns` only decides whether turns are projected into the
        // response; it must not change subscription resolution. A
        // metadata-only read that still loaded history reuses it as well.
        let metadata_only = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("metadata read")
            .history
            .expect("history is still loaded for usage snapshots");
        let from_metadata_only = store
            .read_thread_subscriptions_with_history(thread_id, false, Some(metadata_only.items.as_slice()))
            .await
            .expect("subscriptions from metadata-only history");
        assert_eq!(
            from_metadata_only,
            Some(subscription_snapshot_for(thread_id))
        );
        assert_eq!(
            scans.load(ordering),
            1,
            "reusing history must stay scan-free regardless of include_turns"
        );
    }

    #[tokio::test]
    async fn history_subscriptions_require_proven_thread_identity() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let uuid = Uuid::from_u128(402);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path = write_session_file(home.path(), "2025-01-03T20-05-00", uuid)
            .expect("session file");
        let expected = subscription_snapshot_for(thread_id);
        append_subscriptions_to_rollout(path.as_path(), thread_id, expected.clone()).await;

        // Re-label the leading SessionMeta so the history no longer proves it
        // belongs to `thread_id`; the snapshot itself is still present.
        let mut items = RolloutRecorder::load_rollout_snapshot(path.as_path())
            .await
            .expect("snapshot")
            .items;
        let foreign_id = ThreadId::new();
        for item in &mut items {
            if let RolloutItem::SessionMeta(meta) = item {
                meta.meta.id = foreign_id;
                break;
            }
        }

        let scans = &store.subscription_rollout_scans;
        let ordering = std::sync::atomic::Ordering::Relaxed;
        let subscriptions = store
            .read_thread_subscriptions_with_history(thread_id, false, Some(items.as_slice()))
            .await
            .expect("subscriptions should fall back to rollout");
        assert_eq!(subscriptions, Some(expected));
        assert_eq!(
            scans.load(ordering),
            1,
            "history for another thread must not be trusted"
        );
    }

    #[tokio::test]
    async fn sqlite_subscription_snapshot_wins_over_history() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(403);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let path = write_session_file(home.path(), "2025-01-03T20-10-00", uuid)
            .expect("session file");
        append_subscriptions_to_rollout(
            path.as_path(),
            thread_id,
            subscription_snapshot_for(thread_id),
        )
        .await;
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config, Some(runtime.clone()));
        store
            .update_thread_metadata(crate::UpdateThreadMetadataParams {
                thread_id,
                patch: crate::ThreadMetadataPatch {
                    subscriptions: Some(Vec::new()),
                    ..Default::default()
                },
                include_archived: false,
            })
            .await
            .expect("clear sqlite subscriptions");
        assert_eq!(
            runtime
                .get_thread_subscriptions(thread_id)
                .await
                .expect("sqlite subscriptions"),
            Some(Vec::new())
        );
        let history = store
            .read_thread(ReadThreadParams {
                thread_id,
                include_archived: false,
                include_history: true,
            })
            .await
            .expect("read history")
            .history
            .expect("history should be present");

        let scans = &store.subscription_rollout_scans;
        let ordering = std::sync::atomic::Ordering::Relaxed;
        let subscriptions = store
            .read_thread_subscriptions_with_history(thread_id, false, Some(history.items.as_slice()))
            .await
            .expect("subscriptions");
        assert_eq!(
            subscriptions,
            Some(Vec::new()),
            "an explicit sqlite snapshot must win over history"
        );
        assert_eq!(scans.load(ordering), 0);
    }

    #[tokio::test]
    async fn archive_status_reads_metadata_without_touching_rollout() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            config.sqlite_home.clone(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));

        let active_uuid = Uuid::from_u128(401);
        let active_id = ThreadId::from_string(&active_uuid.to_string()).expect("thread id");
        let active_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", active_uuid).expect("session");
        let archived_uuid = Uuid::from_u128(402);
        let archived_id = ThreadId::from_string(&archived_uuid.to_string()).expect("thread id");
        let archived_path = home
            .path()
            .join(rollout_api::ARCHIVED_SESSIONS_SUBDIR)
            .join(format!("rollout-2025-01-03T12-00-01-{archived_uuid}.jsonl"));

        let mut active_builder =
            ThreadMetadataBuilder::new(active_id, active_path, Utc::now(), SessionSource::Cli);
        active_builder.model_provider = Some(config.default_model_provider_id.clone());
        runtime
            .upsert_thread(&active_builder.build(&config.default_model_provider_id))
            .await
            .expect("upsert active");
        let mut archived_builder =
            ThreadMetadataBuilder::new(archived_id, archived_path, Utc::now(), SessionSource::Cli);
        archived_builder.model_provider = Some(config.default_model_provider_id.clone());
        archived_builder.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&archived_builder.build(&config.default_model_provider_id))
            .await
            .expect("upsert archived");

        // Neither rollout is readable. A metadata-only answer must still succeed,
        // which proves the archived fact never parses rollout content.
        assert_eq!(
            store.read_thread_archive_status(active_id).await.unwrap(),
            Some(crate::ThreadArchiveStatus { archived: false })
        );
        assert_eq!(
            store
                .read_thread_archive_status(archived_id)
                .await
                .unwrap(),
            Some(crate::ThreadArchiveStatus { archived: true })
        );
        assert!(
            store
                .read_thread_archive_status(ThreadId::new())
                .await
                .unwrap()
                .is_none(),
            "unknown thread must report no metadata answer"
        );

        // A legacy rollout already under the archived directory counts as
        // archived even if the metadata row was never marked, matching the
        // rollout-backed read.
        let legacy_uuid = Uuid::from_u128(403);
        let legacy_id = ThreadId::from_string(&legacy_uuid.to_string()).expect("thread id");
        let legacy_path = home
            .path()
            .join(rollout_api::ARCHIVED_SESSIONS_SUBDIR)
            .join(format!("rollout-2025-01-03T12-00-02-{legacy_uuid}.jsonl"));
        let mut legacy_builder =
            ThreadMetadataBuilder::new(legacy_id, legacy_path, Utc::now(), SessionSource::Cli);
        legacy_builder.model_provider = Some(config.default_model_provider_id.clone());
        runtime
            .upsert_thread(&legacy_builder.build(&config.default_model_provider_id))
            .await
            .expect("upsert legacy archived");
        assert_eq!(
            store.read_thread_archive_status(legacy_id).await.unwrap(),
            Some(crate::ThreadArchiveStatus { archived: true })
        );

        // Without a state DB there is no metadata index; callers must fall back.
        let no_db_store = LocalThreadStore::new(config, /*state_db*/ None);
        assert_eq!(
            no_db_store.read_thread_archive_status(active_id).await.unwrap(),
            None
        );
    }
}
