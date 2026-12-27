use crate::config::RolloutConfig;
use crate::config::RolloutConfigView;
use crate::list::Cursor;
use crate::list::SortDirection;
use crate::list::ThreadSortKey;
use crate::metadata;
use crate::sqlite_metrics;
use chrono::DateTime;
use chrono::Utc;
use utils_absolute_path::normalize_for_path_comparison_or_original;
use protocol::ThreadId;
use protocol::dynamic_tools::DynamicToolSpec;
use protocol::protocol::RolloutItem;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadSkill;
use serde_json::Value;
use state_api::Anchor;
pub use state_api::LogEntry;
use state_api::SharedStateDbRuntime;
use state_api::SortDirection as StateSortDirection;
use state_api::SortKey as StateSortKey;
use state_api::StateDbRuntime;
use state_api::ThreadMetadataBuilder;
use state_api::ThreadsPage;
use std::path::Path;
use std::path::PathBuf;
use std::time::Duration;
use std::time::Instant;
use tracing::info;
use tracing::warn;

/// Core-facing handle to the SQLite-backed state runtime.
pub type StateDbHandle = SharedStateDbRuntime;

/// First wait between backfill-gate polls. The wait doubles up to
/// [`STARTUP_BACKFILL_MAX_POLL_INTERVAL`] so a startup that is waiting on
/// another worker's lease does not spin every second.
#[cfg(not(test))]
const STARTUP_BACKFILL_INITIAL_POLL_INTERVAL: Duration = Duration::from_millis(100);
#[cfg(test)]
const STARTUP_BACKFILL_INITIAL_POLL_INTERVAL: Duration = Duration::from_millis(10);
#[cfg(not(test))]
const STARTUP_BACKFILL_MAX_POLL_INTERVAL: Duration = Duration::from_secs(1);
#[cfg(test)]
const STARTUP_BACKFILL_MAX_POLL_INTERVAL: Duration = Duration::from_millis(100);
#[cfg(not(test))]
const STARTUP_BACKFILL_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(test)]
const STARTUP_BACKFILL_WAIT_TIMEOUT: Duration = Duration::from_secs(2);

/// Minimum age a thread row must reach before a listing read reports it as a
/// stale rollout path.
///
/// A brand-new thread inserts its metadata row before the rollout file is
/// materialized, so a listing that races the live writer can observe a
/// missing path for a row that is about to become valid. Recent rows are only
/// filtered out of this page silently; older rows additionally emit a
/// discrepancy log. Listing is a read path and never deletes the row: an
/// `io::Error` from the existence probe (permissions, transient filesystem
/// failures) is not proof the rollout is gone, and deleting here would also
/// cascade into child tables.
const STALE_ROLLOUT_PATH_AGE: chrono::Duration = chrono::Duration::seconds(60);

/// Initialize the state runtime for thread state persistence.
///
/// This is the process entry point for local state: it opens the SQLite-backed
/// runtime, applies rollout metadata backfills as needed, and returns the
/// initialized handle.
pub async fn init(config: &impl RolloutConfigView) -> Option<StateDbHandle> {
    let config = RolloutConfig::from_view(config);
    match try_init_with_roots(
        config.codex_home,
        config.sqlite_home,
        config.model_provider_id,
    )
    .await
    {
        Ok(runtime) => Some(runtime),
        Err(err) => {
            emit_startup_warning(&format!("failed to initialize state runtime: {err}"));
            None
        }
    }
}

/// Initialize the state runtime and return any initialization error to the caller.
///
/// Prefer [`init`] unless the caller needs to surface the exact failure after
/// tracing or UI setup has completed.
pub async fn try_init(config: &impl RolloutConfigView) -> anyhow::Result<StateDbHandle> {
    let config = RolloutConfig::from_view(config);
    try_init_with_roots_inner(
        config.codex_home,
        config.sqlite_home,
        config.model_provider_id,
        /*backfill_lease_seconds*/ None,
    )
    .await
    .map(|runtime| runtime as StateDbHandle)
}

async fn try_init_with_roots(
    codex_home: PathBuf,
    sqlite_home: PathBuf,
    default_model_provider_id: String,
) -> anyhow::Result<StateDbHandle> {
    try_init_with_roots_inner(
        codex_home,
        sqlite_home,
        default_model_provider_id,
        /*backfill_lease_seconds*/ None,
    )
    .await
    .map(|runtime| runtime as StateDbHandle)
}

#[cfg(test)]
async fn try_init_with_roots_and_backfill_lease(
    codex_home: PathBuf,
    sqlite_home: PathBuf,
    default_model_provider_id: String,
    backfill_lease_seconds: i64,
) -> anyhow::Result<std::sync::Arc<state::StateRuntime>> {
    try_init_with_roots_inner(
        codex_home,
        sqlite_home,
        default_model_provider_id,
        Some(backfill_lease_seconds),
    )
    .await
}

async fn try_init_with_roots_inner(
    codex_home: PathBuf,
    sqlite_home: PathBuf,
    default_model_provider_id: String,
    backfill_lease_seconds: Option<i64>,
) -> anyhow::Result<std::sync::Arc<state::StateRuntime>> {
    let runtime = state::StateRuntime::init(sqlite_home.clone(), default_model_provider_id.clone())
        .await
        .map_err(|err| {
            anyhow::anyhow!(
                "failed to initialize state runtime at {}: {err}",
                sqlite_home.display()
            )
        })?;
    // Migrate titles that older builds stored only in the legacy session index
    // before the backfill gate so they are visible immediately after upgrade.
    metadata::migrate_legacy_session_index_titles(runtime.as_ref(), codex_home.as_path()).await;
    let backfill_gate_started = Instant::now();
    let backfill_gate_result = wait_for_backfill_gate(
        runtime.as_ref(),
        codex_home.as_path(),
        default_model_provider_id.as_str(),
        backfill_lease_seconds,
    )
    .await;
    state::record_backfill_gate(
        /*telemetry*/ None,
        backfill_gate_started.elapsed(),
        &backfill_gate_result,
    );
    backfill_gate_result?;
    // Older archive paths moved the rollout and marked the row archived without
    // writing a terminal lifecycle, leaving `active` rows whose rollout no longer
    // exists. There is no live turn behind such a row, so settle it once at
    // startup. Best-effort: a repair failure must not block startup.
    match runtime
        .repair_archived_active_threads_without_rollout()
        .await
    {
        Ok(repaired) if repaired > 0 => {
            info!("settled {repaired} stale archived thread lifecycle status(es) at startup");
        }
        Ok(_) => {}
        Err(err) => {
            warn!("failed to settle stale archived thread lifecycle statuses: {err}");
        }
    }
    Ok(runtime)
}

async fn wait_for_backfill_gate(
    runtime: &state::StateRuntime,
    codex_home: &Path,
    default_model_provider_id: &str,
    backfill_lease_seconds: Option<i64>,
) -> anyhow::Result<()> {
    let wait_started = Instant::now();
    let mut reported_wait = false;
    let mut poll_interval = STARTUP_BACKFILL_INITIAL_POLL_INTERVAL;
    loop {
        let backfill_state = runtime.get_backfill_state().await.map_err(|err| {
            anyhow::anyhow!(
                "failed to read backfill state at {}: {err}",
                codex_home.display()
            )
        })?;
        if backfill_state.status == state::BackfillStatus::Complete {
            return Ok(());
        }

        if let Some(backfill_lease_seconds) = backfill_lease_seconds {
            metadata::backfill_sessions_with_lease(
                runtime,
                codex_home,
                default_model_provider_id,
                backfill_lease_seconds,
            )
            .await;
        } else {
            metadata::backfill_sessions(runtime, codex_home, default_model_provider_id).await;
        }
        let backfill_state = runtime.get_backfill_state().await.map_err(|err| {
            anyhow::anyhow!(
                "failed to read backfill state at {} after startup backfill: {err}",
                codex_home.display()
            )
        })?;
        if backfill_state.status == state::BackfillStatus::Complete {
            return Ok(());
        }
        if wait_started.elapsed() >= STARTUP_BACKFILL_WAIT_TIMEOUT {
            return Err(anyhow::anyhow!(
                "timed out waiting for state db backfill at {} after {:?} (status: {})",
                codex_home.display(),
                STARTUP_BACKFILL_WAIT_TIMEOUT,
                backfill_state.status.as_str()
            ));
        }

        let message = format!(
            "state db backfill is {} at {}; waiting up to {:?} before retrying startup initialization",
            backfill_state.status.as_str(),
            codex_home.display(),
            STARTUP_BACKFILL_WAIT_TIMEOUT,
        );
        if reported_wait {
            info!("{message}");
        } else {
            emit_startup_warning(&message);
            reported_wait = true;
        }
        tokio::time::sleep(poll_interval).await;
        poll_interval = (poll_interval * 2).min(STARTUP_BACKFILL_MAX_POLL_INTERVAL);
    }
}

fn emit_startup_warning(message: &str) {
    warn!("{message}");
    if !tracing::dispatcher::has_been_set() {
        {
            eprintln!("{message}");
        }
    }
}

/// Build a SQLite telemetry recorder backed by a metrics sink.
pub fn sqlite_telemetry_recorder(
    metrics: std::sync::Arc<dyn metrics_api::MetricsSink>,
    originator: &str,
) -> state::DbTelemetryHandle {
    sqlite_metrics::recorder(metrics, originator)
}

fn cursor_to_anchor(cursor: Option<&Cursor>) -> Option<Anchor> {
    let cursor = cursor?;
    let millis = cursor.timestamp().unix_timestamp_nanos() / 1_000_000;
    let millis = i64::try_from(millis).ok()?;
    let ts = chrono::DateTime::<Utc>::from_timestamp_millis(millis)?;
    let id = cursor
        .id()
        .and_then(|id| ThreadId::from_string(id.to_string().as_str()).ok());
    Some(Anchor { ts, id })
}

pub fn normalize_cwd_for_state_db(cwd: &Path) -> PathBuf {
    normalize_for_path_comparison_or_original(cwd)
}

/// List thread metadata from SQLite without rollout directory traversal.
#[allow(clippy::too_many_arguments)]
pub async fn list_threads_db(
    context: Option<&dyn StateDbRuntime>,
    _codex_home: &Path,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    sort_direction: SortDirection,
    allowed_sources: &[SessionSource],
    model_providers: Option<&[String]>,
    cwd_filters: Option<&[PathBuf]>,
    archived: bool,
    search_term: Option<&str>,
    validate_rollout_paths: bool,
) -> Option<ThreadsPage> {
    let ctx = context?;
    let anchor = cursor_to_anchor(cursor);
    let allowed_sources: Vec<String> = allowed_sources
        .iter()
        .map(|value| match serde_json::to_value(value) {
            Ok(Value::String(s)) => s,
            Ok(other) => other.to_string(),
            Err(_) => String::new(),
        })
        .collect();
    let model_providers = model_providers.map(<[String]>::to_vec);
    let normalized_cwd_filters = cwd_filters.map(|filters| {
        filters
            .iter()
            .map(|cwd| normalize_cwd_for_state_db(cwd))
            .collect::<Vec<_>>()
    });
    match ctx
        .list_threads(
            page_size,
            archived,
            allowed_sources.as_slice(),
            model_providers.as_deref(),
            normalized_cwd_filters.as_deref(),
            anchor.as_ref(),
            match sort_key {
                ThreadSortKey::CreatedAt => StateSortKey::CreatedAt,
                ThreadSortKey::UpdatedAt => StateSortKey::UpdatedAt,
            },
            match sort_direction {
                SortDirection::Asc => StateSortDirection::Asc,
                SortDirection::Desc => StateSortDirection::Desc,
            },
            search_term,
        )
        .await
    {
        Ok(mut page) => {
            if validate_rollout_paths {
                let mut valid_items = Vec::with_capacity(page.items.len());
                let stale_cutoff = Utc::now() - STALE_ROLLOUT_PATH_AGE;
                for item in page.items {
                    match tokio::fs::try_exists(&item.rollout_path).await {
                        Ok(true) => valid_items.push(item),
                        Ok(false) => {
                            warn!(
                                "state db list_threads returned stale rollout path for thread {}: {}",
                                item.id,
                                item.rollout_path.display()
                            );
                            warn!("state db discrepancy during list_threads_db: stale_db_path_dropped");
                            if item.updated_at < stale_cutoff {
                                warn!(
                                    "state db list_threads kept stale row with missing rollout path for thread {} (updated_at {})",
                                    item.id, item.updated_at
                                );
                            } else {
                                warn!(
                                    "state db list_threads kept recent row with missing rollout path for thread {} (updated_at {})",
                                    item.id, item.updated_at
                                );
                            }
                        }
                        Err(err) => {
                            // The existence probe failed; we cannot tell whether
                            // the rollout is gone, so keep the row visible.
                            warn!(
                                "state db list_threads could not inspect rollout path for thread {}: {}: {err}",
                                item.id,
                                item.rollout_path.display()
                            );
                            warn!("state db discrepancy during list_threads_db: rollout_path_probe_failed");
                            valid_items.push(item);
                        }
                    }
                }
                page.items = valid_items;
            }
            Some(page)
        }
        Err(err) => {
            warn!("state db list_threads failed: {err}");
            None
        }
    }
}

/// Look up the rollout path for a thread id using SQLite.
pub async fn find_rollout_path_by_id(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    archived_only: Option<bool>,
    stage: &str,
) -> Option<PathBuf> {
    let ctx = context?;
    ctx.find_rollout_path_by_id(thread_id, archived_only)
        .await
        .unwrap_or_else(|err| {
            warn!("state db find_rollout_path_by_id failed during {stage}: {err}");
            None
        })
}

/// Get dynamic tools for a thread id using SQLite.
pub async fn get_dynamic_tools(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    stage: &str,
) -> Option<Vec<DynamicToolSpec>> {
    let ctx = context?;
    match ctx.get_dynamic_tools(thread_id).await {
        Ok(tools) => tools,
        Err(err) => {
            warn!("state db get_dynamic_tools failed during {stage}: {err}");
            None
        }
    }
}

/// Persist dynamic tools for a thread id using SQLite, if none exist yet.
pub async fn persist_dynamic_tools(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    tools: Option<&[DynamicToolSpec]>,
    stage: &str,
) {
    let Some(ctx) = context else {
        return;
    };
    if let Err(err) = ctx.persist_dynamic_tools(thread_id, tools).await {
        warn!("state db persist_dynamic_tools failed during {stage}: {err}");
    }
}

/// Get aggregate thread-level skills for a thread id using SQLite.
pub async fn get_thread_skills(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    stage: &str,
) -> Option<Vec<ThreadSkill>> {
    let ctx = context?;
    match ctx.get_thread_skills(thread_id).await {
        Ok(skills) => skills,
        Err(err) => {
            warn!("state db get_thread_skills failed during {stage}: {err}");
            None
        }
    }
}

/// Persist aggregate thread-level skills for a thread id using SQLite.
pub async fn persist_thread_skills(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    skills: Option<&[ThreadSkill]>,
    stage: &str,
) {
    let Some(ctx) = context else {
        return;
    };
    if let Err(err) = ctx.persist_thread_skills(thread_id, skills).await {
        warn!("state db persist_thread_skills failed during {stage}: {err}");
    }
}

pub async fn mark_thread_memory_mode_polluted(
    context: Option<&dyn StateDbRuntime>,
    thread_id: ThreadId,
    stage: &str,
) {
    let Some(ctx) = context else {
        return;
    };
    if let Err(err) = ctx.mark_thread_memory_mode_polluted(thread_id).await {
        warn!("state db mark_thread_memory_mode_polluted failed during {stage}: {err}");
    }
}

/// Reconcile rollout items into SQLite, falling back to scanning the rollout file.
pub async fn reconcile_rollout(
    context: Option<&dyn StateDbRuntime>,
    rollout_path: &Path,
    default_provider: &str,
    builder: Option<&ThreadMetadataBuilder>,
    items: &[RolloutItem],
    archived_only: Option<bool>,
    new_thread_memory_mode: Option<&str>,
) {
    let Some(ctx) = context else {
        return;
    };
    if builder.is_some() || !items.is_empty() {
        apply_rollout_items(
            Some(ctx),
            rollout_path,
            default_provider,
            builder,
            items,
            "reconcile_rollout",
            new_thread_memory_mode,
            /*updated_at_override*/ None,
        )
        .await;
        return;
    }
    let (outcome, followups) =
        match metadata::extract_metadata_and_followups_from_rollout(rollout_path, default_provider)
            .await
        {
            Ok(outcome) => outcome,
            Err(err) => {
                warn!(
                    "state db reconcile_rollout extraction failed {}: {err}",
                    rollout_path.display()
                );
                return;
            }
        };
    let mut metadata = outcome.metadata;
    // Older rollouts predate the `memory_mode` field. `threads.memory_mode`
    // defaults to 'enabled' (migration 0018) and threads created without an
    // explicit mode were enabled, so reconciling such a rollout must keep that
    // established compatibility default instead of clearing the column.
    let memory_mode = outcome.memory_mode.unwrap_or_else(|| "enabled".to_string());
    metadata.cwd = normalize_cwd_for_state_db(&metadata.cwd);
    // Merge the stored row and upsert in one IMMEDIATE transaction so a
    // concurrent writer cannot interleave a stale snapshot.
    let thread_id = metadata.id;
    let upsert_result = ctx
        .update_thread_metadata_atomic_if_with_memory_mode(
            thread_id,
            Box::new(move |existing| {
                if let Some(existing_metadata) = existing.as_ref() {
                    metadata.prefer_existing_identity(existing_metadata);
                    metadata.prefer_existing_git_info(existing_metadata);
                    metadata.prefer_existing_subscriptions(existing_metadata);
                    metadata.prefer_existing_reconciled_run_config(existing_metadata);
                }
                apply_archived_only(&mut metadata, archived_only);
                Some(metadata)
            }),
            memory_mode.as_str(),
        )
        .await;
    if let Err(err) = upsert_result {
        warn!(
            "state db reconcile_rollout upsert failed {}: {err}",
            rollout_path.display()
        );
        return;
    }
    if let Some(session_meta_id) = followups.session_meta_id {
        persist_dynamic_tools(
            Some(ctx),
            session_meta_id,
            followups.dynamic_tools.as_deref(),
            "reconcile_rollout",
        )
        .await;
        persist_thread_skills(
            Some(ctx),
            session_meta_id,
            followups.skills.as_deref(),
            "reconcile_rollout",
        )
        .await;
    } else {
        warn!(
            "state db reconcile_rollout missing session meta {}",
            rollout_path.display()
        );
    }
}

/// Repair a thread's rollout path after filesystem fallback succeeds.
pub async fn read_repair_rollout_path(
    context: Option<&dyn StateDbRuntime>,
    thread_id: Option<ThreadId>,
    archived_only: Option<bool>,
    rollout_path: &Path,
    default_provider: Option<&str>,
) {
    let Some(ctx) = context else {
        return;
    };

    // Fast path: update an existing metadata row in place, but avoid writes when
    // read-repair computes no effective change. The read, comparison and write
    // happen in one IMMEDIATE transaction so a concurrent writer cannot
    // interleave a stale snapshot.
    let mut saw_existing_metadata = false;
    if let Some(thread_id) = thread_id {
        let repaired_rollout_path = rollout_path.to_path_buf();
        match ctx
            .update_thread_metadata_atomic_if(
                thread_id,
                Box::new(move |existing| {
                    let metadata = existing?;
                    let mut repaired = metadata.clone();
                    repaired.rollout_path = repaired_rollout_path;
                    repaired.cwd = normalize_cwd_for_state_db(&repaired.cwd);
                    apply_archived_only(&mut repaired, archived_only);
                    if repaired == metadata {
                        return None;
                    }
                    warn!(
                        "state db discrepancy during read_repair_rollout_path: upsert_needed (fast path)"
                    );
                    Some(repaired)
                }),
            )
            .await
        {
            Ok(
                state_api::ThreadMetadataAtomicWrite::Written
                | state_api::ThreadMetadataAtomicWrite::Unchanged,
            ) => return,
            Ok(state_api::ThreadMetadataAtomicWrite::Missing) => {}
            Err(err) => {
                warn!(
                    "state db read-repair upsert failed for {}: {err}",
                    rollout_path.display()
                );
                saw_existing_metadata = true;
            }
        }
    }

    // Slow path: when the row is missing/unreadable (or direct upsert failed),
    // rebuild metadata from rollout contents and reconcile it into SQLite.
    if !saw_existing_metadata {
        warn!("state db discrepancy during read_repair_rollout_path: upsert_needed (slow path)");
    }
    // `reconcile_rollout` extracts the rollout's own provider from the same
    // single parse, so there is no need to pre-read the leading session_meta
    // here. Callers that know the configured default pass it; the reconcile
    // only falls back to `default_provider` when the rollout declares none.
    reconcile_rollout(
        Some(ctx),
        rollout_path,
        default_provider.unwrap_or_default(),
        /*builder*/ None,
        &[],
        archived_only,
        /*new_thread_memory_mode*/ None,
    )
    .await;
}

/// Apply rollout items incrementally to SQLite.
#[allow(clippy::too_many_arguments)]
pub async fn apply_rollout_items(
    context: Option<&dyn StateDbRuntime>,
    rollout_path: &Path,
    default_provider: &str,
    builder: Option<&ThreadMetadataBuilder>,
    items: &[RolloutItem],
    stage: &str,
    new_thread_memory_mode: Option<&str>,
    updated_at_override: Option<DateTime<Utc>>,
) {
    let Some(ctx) = context else {
        return;
    };
    let mut builder = match builder {
        Some(builder) => builder.clone(),
        None => match metadata::builder_from_items(items, rollout_path) {
            Some(builder) => builder,
            None => {
                warn!(
                    "state db apply_rollout_items missing builder during {stage}: {}",
                    rollout_path.display()
                );
                warn!("state db discrepancy during apply_rollout_items: {stage}, missing_builder");
                return;
            }
        },
    };
    if builder.model_provider.is_none() {
        builder.model_provider = Some(default_provider.to_string());
    }
    builder.rollout_path = rollout_path.to_path_buf();
    builder.cwd = normalize_cwd_for_state_db(&builder.cwd);
    if let Err(err) = ctx
        .apply_rollout_items(&builder, items, new_thread_memory_mode, updated_at_override)
        .await
    {
        warn!(
            "state db apply_rollout_items failed during {stage} for {}: {err}",
            rollout_path.display()
        );
    }
}

pub async fn touch_thread_updated_at(
    context: Option<&dyn StateDbRuntime>,
    thread_id: Option<ThreadId>,
    updated_at: DateTime<Utc>,
    stage: &str,
) -> bool {
    let Some(ctx) = context else {
        return false;
    };
    let Some(thread_id) = thread_id else {
        return false;
    };
    ctx.touch_thread_updated_at(thread_id, updated_at)
        .await
        .unwrap_or_else(|err| {
            warn!("state db touch_thread_updated_at failed during {stage} for {thread_id}: {err}");
            false
        })
}

fn apply_archived_only(metadata: &mut state_api::ThreadMetadata, archived_only: Option<bool>) {
    match archived_only {
        Some(true) if metadata.archived_at.is_none() => {
            metadata.archived_at = Some(metadata.updated_at);
        }
        Some(false) => {
            metadata.archived_at = None;
        }
        Some(true) | None => {}
    }
}

#[cfg(test)]
#[path = "state_db_tests.rs"]
mod tests;
