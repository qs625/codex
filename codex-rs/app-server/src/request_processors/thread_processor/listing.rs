use super::*;
use app_server_protocol::CommandExecutionStatus;
use app_server_protocol::EffectiveInitContext;
use app_server_protocol::GitInfo as ApiGitInfo;
use app_server_protocol::ThreadLifecycleActiveFlag;
#[cfg(test)]
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleWaitReason;
use app_server_protocol::ThreadStatusChangedNotification;
use futures::FutureExt;
use futures::StreamExt;
use git_info::collect_git_info;
use git_info::get_git_repo_root;
use std::collections::BTreeSet;
use std::collections::HashSet;
use std::future::Future;

const THREAD_LIST_READ_CONCURRENCY: usize = 8;

/// Bounded fan-out for the per-thread restart-recovery evaluation. Each row
/// only touches its own status-transition lock plus read-only runtime
/// snapshots, so distinct rows are independent; the durable boundary scan
/// (the expensive part) is what benefits from running in parallel.
///
/// Kept at 4: each scan first resolves the rollout path through the shared
/// SQLite pool (`max_connections(5)`) and then `spawn_blocking`s a reverse read
/// of the rollout file, so fanning out wider mostly adds pool/blocking-thread
/// contention against foreground `thread/read`/`turn/start` for little extra
/// throughput. Four is enough to turn the ~27ms/thread serial cost into a few
/// parallel waves on a cold first `thread/list`.
const RESTART_RECOVERY_SCAN_CONCURRENCY: usize = 4;

/// Bounded fan-out for the per-cwd config load that feeds the restart-recovery
/// agent-role gate.
///
/// Each distinct cwd costs one `load_latest_config`, which re-reads that cwd's
/// config layer stack (file IO plus, when configured, a thread-config fetch).
/// The loads are independent: every cwd reads its own layer stack, and the
/// shared pieces (`CloudRequirementsLoader`, the `ThreadConfigLoader` handle)
/// are read-only or internally synchronized, so there is no shared mutable
/// state to serialize on. With ~59 distinct cwds on a large install, eight
/// in flight turns a ~59 × 10ms serial prefix into a handful of waves without
/// opening a wide fan-out against the config loader.
const RESTART_RECOVERY_AGENT_ROLE_CONFIG_CONCURRENCY: usize = 8;

struct ThreadListFilters {
    model_providers: Option<Vec<String>>,
    source_kinds: Option<Vec<ThreadSourceKind>>,
    archived: bool,
    cwd_filters: Option<Vec<PathBuf>>,
    search_term: Option<String>,
    use_state_db_only: bool,
}

struct ThreadListQuery {
    requested_page_size: usize,
    cursor: Option<String>,
    sort_key: StoreThreadSortKey,
    sort_direction: SortDirection,
    model_providers: Option<Vec<String>>,
    allowed_sources: Vec<protocol::protocol::SessionSource>,
    source_kind_filter: Option<Vec<ThreadSourceKind>>,
    archived: bool,
    cwd_filters: Option<Vec<PathBuf>>,
    search_term: Option<String>,
    use_state_db_only: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct LiveThreadLifecycleOverlay {
    status: ThreadLifecycleStatus,
    has_live_in_progress_turn: bool,
    has_live_metadata_evidence: bool,
}

impl LiveThreadLifecycleOverlay {
    fn new(
        status: ThreadLifecycleStatus,
        has_live_in_progress_turn: bool,
        has_live_metadata_evidence: bool,
    ) -> Self {
        Self {
            status,
            has_live_in_progress_turn,
            has_live_metadata_evidence,
        }
    }
}

struct ListedThreadProjection {
    thread_id: ThreadId,
    thread: Thread,
    stored_lifecycle_status: Option<ThreadLifecycleStatus>,
    lifecycle_overlay: LiveThreadLifecycleOverlay,
}

/// Outcome of evaluating one listed thread for restart recovery.
struct RestartRecoveryVerdict {
    /// One of the existing decision labels (`ephemeral`, `lifecycle`,
    /// `invalid_id`, `unknown_agent_role`, `active_turn`, `owner_busy`,
    /// `provenance`, `provenance_busy`, `watch_mismatch`,
    /// `admission_changed`, `eligible`).
    decision: &'static str,
    /// Whether this row actually issued the durable boundary scan. A timed-out
    /// scan still counts (the work was started); a vetoed row does not. This
    /// feeds `restart_recovery_scanned_threads` with the same meaning as the
    /// serial pass.
    scanned: bool,
    /// Whether this row's durable-boundary probe was served from the
    /// process-local result cache instead of re-reading the rollout tail.
    /// Purely observational; feeds `restart_recovery_cache_hits`.
    cache_hit: bool,
}

/// Phase timings for one `thread/list` handler. Each bucket is only filled when
/// the shared performance-timings gate is enabled, so a normal install reads no
/// clock for them. `store_ms` is the store listing (filesystem scan + SQLite
/// reconcile); `project_ms` is the live-overlay projection; `git_info_ms` is
/// the git-info collection inside projection.
#[derive(Debug, Default)]
pub(super) struct ThreadListTimings {
    pub(super) trace_enabled: bool,
    pub(super) store: Option<std::time::Duration>,
    pub(super) project: Option<std::time::Duration>,
    pub(super) git_info: Option<std::time::Duration>,
    /// Whole restart-recovery pass: marker scan, per-thread watch-lock wait,
    /// native veto checks, and the on-disk boundary scan (not scan time alone).
    pub(super) restart_recovery: Option<std::time::Duration>,
    pub(super) restart_recovery_scanned_threads: usize,
    /// Rows whose durable-boundary probe was answered by the process-local
    /// result cache. `scanned_threads` counts every row that issued the probe
    /// (including a timed-out or early-returning one); `cache_hits` is the
    /// subset served from the cache. So `scanned_threads - cache_hits` is the
    /// number of probes that were *not* cache hits, not a count of rows that
    /// necessarily read a rollout tail (a miss may still early-return or time
    /// out without reading one).
    pub(super) restart_recovery_cache_hits: usize,
}

impl ThreadListTimings {
    pub(super) fn new() -> Self {
        Self {
            trace_enabled: model_service::performance_timings_enabled(),
            ..Self::default()
        }
    }
}

struct ThreadReadView {
    thread: Thread,
    persisted_items: Option<Vec<RolloutItem>>,
    effective_init_context: Option<EffectiveInitContext>,
}

fn is_in_progress_command_with_process(item: &ThreadItem) -> bool {
    matches!(
        item,
        ThreadItem::CommandExecution {
            status: CommandExecutionStatus::InProgress,
            process_id: Some(_),
            ..
        }
    )
}

/// Drop in-progress command display facts whose process is not running.
///
/// `running_process_ids` is the authoritative live set. An in-progress item
/// without a `process_id` is kept: it has no process to check and dropping it
/// would hide a real command that predates process ids.
///
/// A `process_id` that does not parse as an `i32` is also kept. Dropping means
/// "this process is gone", but a parse failure only means "this process cannot
/// be verified" — unverifiable is not the same as dead, and hiding a live
/// command is the same class of bug in the opposite direction.
fn retain_running_active_command_items(thread: &mut Thread, running_process_ids: &[i32]) {
    let Some(items) = thread.active_command_items.as_mut() else {
        return;
    };
    items.retain(|item| match item {
        ThreadItem::CommandExecution {
            status: CommandExecutionStatus::InProgress,
            process_id: Some(process_id),
            ..
        } => match process_id.parse::<i32>() {
            Ok(process_id) => running_process_ids.contains(&process_id),
            Err(_) => true,
        },
        _ => true,
    });
}

/// Persisted `active-commands` facts can outlive the process they describe: a
/// background command whose exit was never persisted keeps an `InProgress` item
/// with a `process_id` that is no longer running. The live command runtime is
/// the authority on what is running right now, so drop any in-progress item
/// whose process is not in that set.
async fn reconcile_active_command_items_with_live_processes(
    live_thread_inspection: &dyn thread_service_api::LiveThreadInspectionRuntime,
    thread_id: ThreadId,
    thread: &mut Thread,
) {
    if thread
        .active_command_items
        .as_ref()
        .is_none_or(|items| !items.iter().any(is_in_progress_command_with_process))
    {
        return;
    }
    let running = live_thread_inspection
        .live_running_command_process_ids(thread_id)
        .await;
    retain_running_active_command_items(thread, &running);
}

impl ThreadListQuery {
    fn new(
        requested_page_size: usize,
        cursor: Option<String>,
        sort_key: StoreThreadSortKey,
        sort_direction: SortDirection,
        filters: ThreadListFilters,
        default_model_providers: Vec<String>,
    ) -> Self {
        let ThreadListFilters {
            model_providers,
            source_kinds,
            archived,
            cwd_filters,
            search_term,
            use_state_db_only,
        } = filters;
        let model_providers = match model_providers {
            Some(providers) if providers.is_empty() => None,
            Some(providers) => Some(providers),
            None => Some(default_model_providers),
        };
        let (allowed_sources, source_kind_filter) = compute_source_filters(source_kinds);

        Self {
            requested_page_size,
            cursor,
            sort_key,
            sort_direction,
            model_providers,
            allowed_sources,
            source_kind_filter,
            archived,
            cwd_filters,
            search_term,
            use_state_db_only,
        }
    }

    fn store_sort_direction(&self) -> StoreSortDirection {
        match self.sort_direction {
            SortDirection::Asc => StoreSortDirection::Asc,
            SortDirection::Desc => StoreSortDirection::Desc,
        }
    }

    fn store_params(&self, page_size: usize, cursor: Option<String>) -> StoreListThreadsParams {
        StoreListThreadsParams {
            page_size,
            cursor,
            sort_key: self.sort_key,
            sort_direction: self.store_sort_direction(),
            allowed_sources: self.allowed_sources.clone(),
            model_providers: self.model_providers.clone(),
            cwd_filters: self.cwd_filters.clone(),
            archived: self.archived,
            search_term: self.search_term.clone(),
            use_state_db_only: self.use_state_db_only,
        }
    }

    fn accepts_post_store_thread(&self, thread: &StoredThread) -> bool {
        self.source_kind_filter
            .as_ref()
            .is_none_or(|filter| source_kind_matches(&thread.source, filter))
            && self.cwd_filters.as_ref().is_none_or(|expected_cwds| {
                expected_cwds.iter().any(|expected_cwd| {
                    path_utils::paths_match_after_normalization(&thread.cwd, expected_cwd)
                })
            })
    }
}

impl ThreadRequestProcessor {
    pub(super) async fn thread_list_response_inner(
        &self,
        params: ThreadListParams,
        timings: &mut ThreadListTimings,
    ) -> Result<ThreadListResponse, JSONRPCErrorError> {
        let ThreadListParams {
            cursor,
            limit,
            sort_key,
            sort_direction,
            model_providers,
            source_kinds,
            archived,
            cwd,
            use_state_db_only,
            include_restart_recovery,
            search_term,
        } = params;
        let cwd_filters = normalize_thread_list_cwd_filters(cwd)?;

        let requested_page_size = limit
            .map(|value| value as usize)
            .unwrap_or(THREAD_LIST_DEFAULT_LIMIT)
            .clamp(1, THREAD_LIST_MAX_LIMIT);
        let store_sort_key = match sort_key.unwrap_or(ThreadSortKey::CreatedAt) {
            ThreadSortKey::CreatedAt => StoreThreadSortKey::CreatedAt,
            ThreadSortKey::UpdatedAt => StoreThreadSortKey::UpdatedAt,
        };
        let sort_direction = sort_direction.unwrap_or(SortDirection::Desc);
        let store_started = timings.trace_enabled.then(std::time::Instant::now);
        let (stored_threads, next_cursor) = self
            .list_threads_common(
                requested_page_size,
                cursor,
                store_sort_key,
                sort_direction,
                ThreadListFilters {
                    model_providers,
                    source_kinds,
                    archived: archived.unwrap_or(false),
                    cwd_filters,
                    search_term,
                    use_state_db_only,
                },
            )
            .await?;
        timings.store = store_started.map(|started| started.elapsed());
        let backwards_cursor = stored_threads.first().and_then(|thread| {
            thread_backwards_cursor_for_sort_key(thread, store_sort_key, sort_direction)
        });
        // Resolve the system `/self` rows from the already-read metadata before
        // the stored threads are consumed by projection: the durable marker is
        // authoritative and the legacy name is only a fallback, so this needs
        // no extra per-row state DB reads. Only restart recovery consumes it.
        let self_marker_ids = if include_restart_recovery == Some(true) {
            self_marker_thread_ids(&stored_threads)
        } else {
            HashSet::new()
        };
        let project_started = timings.trace_enabled.then(std::time::Instant::now);
        let data = self
            .project_listed_threads(stored_threads, use_state_db_only, timings)
            .await;
        timings.project = project_started.map(|started| started.elapsed());
        let restart_recovery_thread_ids = if include_restart_recovery == Some(true) {
            let restart_recovery_started = timings.trace_enabled.then(std::time::Instant::now);
            let agent_role_known = std::sync::Arc::new(
                restart_recovery_agent_role_known(&self.config_manager, &data).await,
            );
            // Rows are independent of each other: each holds only its own
            // status-transition lock, and the per-thread runtime snapshots are
            // read-only. The durable boundary scan dominates the cost, so fan
            // the evaluation out with a fixed bound while `buffered` keeps the
            // results in `data` order (not completion order).
            let verdicts = collect_bounded_ordered(
                data.iter().cloned(),
                RESTART_RECOVERY_SCAN_CONCURRENCY,
                |thread| {
                    let agent_role_known = std::sync::Arc::clone(&agent_role_known);
                    async move {
                        let agent_role_known = agent_role_known.get(&thread.id).copied();
                        restart_recovery_row_verdict(
                            &thread,
                            agent_role_known,
                            &self.thread_watch_manager,
                            self.live_thread_inspection.as_ref(),
                            |thread_id| self.thread_store.interrupted_turn_probe(thread_id),
                            &self.thread_state_manager,
                            |thread_id| {
                                let state_db = self.state_db.clone();
                                Box::pin(async move {
                                    match state_db {
                                        Some(state_db) => state_db
                                            .get_thread_goal(thread_id)
                                            .await
                                            .map(|goal| goal.map(|goal| goal.status)),
                                        None => Ok(None),
                                    }
                                })
                            },
                        )
                        .await
                    }
                },
            )
            .await;
            let (ids, scanned_threads, cache_hits) =
                apply_restart_recovery_verdicts(&data, &verdicts, &self_marker_ids);
            timings.restart_recovery = restart_recovery_started.map(|started| started.elapsed());
            timings.restart_recovery_scanned_threads = scanned_threads;
            timings.restart_recovery_cache_hits = cache_hits;
            Some(ids)
        } else {
            None
        };
        Ok(ThreadListResponse {
            data,
            restart_recovery_thread_ids,
            next_cursor,
            backwards_cursor,
        })
    }

    pub(super) async fn thread_loaded_list_response_inner(
        &self,
        params: ThreadLoadedListParams,
    ) -> Result<ThreadLoadedListResponse, JSONRPCErrorError> {
        let ThreadLoadedListParams { cursor, limit } = params;
        let mut data: Vec<String> = self
            .live_thread_inspection
            .list_live_thread_ids()
            .await
            .into_iter()
            .map(|thread_id| thread_id.to_string())
            .collect();

        if data.is_empty() {
            return Ok(ThreadLoadedListResponse {
                data,
                next_cursor: None,
            });
        }

        data.sort();
        let total = data.len();
        let start = match cursor {
            Some(cursor) => {
                let cursor = match ThreadId::from_string(&cursor) {
                    Ok(id) => id.to_string(),
                    Err(_) => return Err(invalid_cursor_error(&cursor)),
                };
                match data.binary_search(&cursor) {
                    Ok(idx) => idx + 1,
                    Err(idx) => idx,
                }
            }
            None => 0,
        };

        let effective_limit = limit.unwrap_or(total as u32).max(1) as usize;
        let end = start.saturating_add(effective_limit).min(total);
        let page = data[start..end].to_vec();
        let next_cursor = page.last().filter(|_| end < total).cloned();

        Ok(ThreadLoadedListResponse {
            data: page,
            next_cursor,
        })
    }

    #[expect(
        clippy::await_holding_invalid_type,
        reason = "the startup-resume guard is held across native-thread load so exactly one resume runs per thread and concurrent reads observe the loaded thread"
    )]
    pub(super) async fn thread_read_response_inner(
        &self,
        params: ThreadReadParams,
        connection_id: ConnectionId,
        timings: &mut ThreadReadTimings,
    ) -> Result<ThreadReadResponse, JSONRPCErrorError> {
        let ThreadReadParams {
            thread_id,
            include_turns,
        } = params;

        let thread_uuid = parse_thread_id(&thread_id)?;

        let mut auto_resume_skipped_for_unknown_agent_role = false;
        let phase_started = std::time::Instant::now();
        // `thread/read` auto-resumes a cold thread, and it may be issued
        // concurrently (several connections or a burst of reads). Every read
        // would otherwise spawn its own Session and its own full set of MCP
        // child processes. Only the first is ever shut down; the extras are
        // orphaned because dropping a Session does not terminate its MCP
        // children. Reuse the same per-thread resume lock `turn/start` and the
        // startup subscription restore already hold so exactly one resume runs
        // and the rest observe the loaded thread.
        let resume_lock = self
            .thread_state_manager
            .startup_resume_lock(thread_uuid)
            .await;
        let resume_result = {
            let lock_wait_started = timings.trace_enabled.then(std::time::Instant::now);
            let _resume_guard = resume_lock.lock().await;
            if let Some(started) = lock_wait_started {
                timings.resume_lock_wait = Some(started.elapsed());
            }
            let body_started = timings.trace_enabled.then(std::time::Instant::now);
            let result = self
                .ensure_native_thread_loaded_for_read(thread_uuid, timings, include_turns)
                .await;
            if let Some(started) = body_started {
                timings.resume_body = Some(started.elapsed());
            }
            result
        };
        timings.auto_resume = Some(phase_started.elapsed());
        // A cold resume derives the restart history from the segment it parsed;
        // the response uses it directly instead of scanning the rollout again.
        let mut resumed_restart_history = None;
        let persisted_run_config = match resume_result {
            Ok(refresh) => {
                resumed_restart_history = refresh.restart_history;
                refresh.run_config
            }
            Err(err) if is_unknown_agent_type_resume_error(&err) => {
                auto_resume_skipped_for_unknown_agent_role = true;
                tracing::warn!(
                    thread_id = %thread_uuid,
                    error = %err.message,
                    "thread/read could not auto-resume stored agent role; returning persisted read-only view"
                );
                None
            }
            Err(err) => return Err(err),
        };
        let phase_started = std::time::Instant::now();
        let listener_result = async {
            if self
                .live_thread_inspection
                .is_live_thread_loaded(thread_uuid)
                .await
            {
                self.ensure_conversation_listener(thread_uuid, connection_id)
                    .await?;
            }
            Ok::<(), JSONRPCErrorError>(())
        }
        .await;
        timings.listener = Some(phase_started.elapsed());
        listener_result?;

        let phase_started = std::time::Instant::now();
        let view_result = self
            .read_thread_view(thread_uuid, include_turns, timings)
            .await;
        timings.view = Some(phase_started.elapsed());
        let ThreadReadView {
            mut thread,
            persisted_items,
            effective_init_context,
        } = view_result.map_err(thread_read_view_error)?;
        if auto_resume_skipped_for_unknown_agent_role && thread.active_command_items.is_none() {
            thread.active_command_items = Some(Vec::new());
        }
        // The unknown-role path derives `run_config` from the persisted items,
        // so it must keep reading them. Every other live read needs only the
        // restart history, which is a durable projection of the rollout and is
        // therefore served from the stat-keyed cache when nothing changed.
        let (persisted_items, runtime_restart_history) =
            if auto_resume_skipped_for_unknown_agent_role {
                let items = match persisted_items {
                    Some(items) => items,
                    None => {
                        let phase_started = std::time::Instant::now();
                        let history_result = self.read_persisted_history(thread_uuid).await;
                        timings.persisted_history = Some(phase_started.elapsed());
                        history_result.map_err(|err| {
                            internal_error(format!(
                                "failed to read persisted history for thread {thread_uuid}: {err}"
                            ))
                        })?
                    }
                };
                let runtime_restart_history = runtime_restart_history(&items);
                (Some(items), runtime_restart_history)
            } else if include_turns {
                match persisted_items {
                    Some(items) => {
                        let runtime_restart_history = runtime_restart_history(&items);
                        (Some(items), runtime_restart_history)
                    }
                    None => {
                        // A cold resume already parsed the segment and handed
                        // back the projection; use it instead of rescanning.
                        // The phase is still reported (near zero) so the
                        // include_turns contract stays observable.
                        let phase_started = std::time::Instant::now();
                        let runtime_restart_history = match resumed_restart_history.take() {
                            Some(runtime_restart_history) => runtime_restart_history,
                            None => read_live_restart_history_cached(
                                self.thread_store.as_ref(),
                                thread_uuid,
                                thread.path.as_deref(),
                            )
                            .await
                            .map_err(|err| {
                                internal_error(format!(
                                    "failed to read persisted history for thread {thread_uuid}: {err}"
                                ))
                            })?,
                        };
                        timings.persisted_history = Some(phase_started.elapsed());
                        (None, runtime_restart_history)
                    }
                }
            } else {
                (None, Vec::new())
            };
        let run_config = if auto_resume_skipped_for_unknown_agent_role {
            latest_thread_run_config(persisted_items.as_deref().unwrap_or_default())
        } else {
            persisted_run_config
        };
        // The inspector never renders MCP image blocks, so shipping their base64
        // data only costs serialization and transfer. Bound it here, at the one
        // response boundary, so no other caller's projection changes.
        let bounded_mcp_images = super::mcp_image_payload::bound_mcp_image_payloads(&mut thread);
        if bounded_mcp_images > 0 {
            tracing::debug!(
                thread_id = %thread_uuid,
                bounded_mcp_images,
                "bounded non-rendered MCP image payloads in thread/read response"
            );
        }
        Ok(ThreadReadResponse {
            thread,
            effective_init_context,
            run_config,
            runtime_restart_history,
        })
    }

    /// Reads the persisted items the unknown-agent-role path needs for its
    /// `run_config`, falling back to a full store read for stores without the
    /// narrow restart-history projection.
    async fn read_persisted_history(
        &self,
        thread_uuid: ThreadId,
    ) -> Result<Vec<RolloutItem>, ThreadStoreError> {
        read_persisted_history(self.thread_store.as_ref(), thread_uuid).await
    }

    async fn list_threads_common(
        &self,
        requested_page_size: usize,
        cursor: Option<String>,
        sort_key: StoreThreadSortKey,
        sort_direction: SortDirection,
        filters: ThreadListFilters,
    ) -> Result<(Vec<StoredThread>, Option<String>), JSONRPCErrorError> {
        let query = ThreadListQuery::new(
            requested_page_size,
            cursor,
            sort_key,
            sort_direction,
            filters,
            self.default_thread_list_model_providers(),
        );
        self.fetch_thread_list_pages(query).await
    }

    async fn project_listed_threads(
        &self,
        stored_threads: Vec<StoredThread>,
        use_state_db_only: bool,
        timings: &mut ThreadListTimings,
    ) -> Vec<Thread> {
        let fallback_provider = self.config.model_provider_id.as_str();
        let projections = if use_state_db_only {
            collect_bounded_ordered(
                stored_threads,
                THREAD_LIST_READ_CONCURRENCY,
                |mut stored_thread| async move {
                    let thread_id = stored_thread.thread_id;
                    let stored_lifecycle_status = stored_thread.thread_status.take();
                    // Enforce the metadata-only contract even for a store
                    // implementation that unexpectedly attaches history to a
                    // list row.
                    stored_thread.history = None;
                    let (mut thread, _) = thread_from_stored_thread(
                        stored_thread,
                        fallback_provider,
                        &self.config.cwd,
                    );
                    // thread/list lifecycle comes from state DB metadata plus a live
                    // runtime overlay. Persisted rollout history is not a lifecycle
                    // authority for list: repairing from it here makes metadata-only
                    // listing scale with every rollout. thread/read owns the narrow
                    // compatibility repair for legacy stale terminal metadata.
                    thread.lifecycle_status = cold_thread_lifecycle_status(
                        stored_lifecycle_status
                            .as_ref()
                            .unwrap_or(&ThreadLifecycleStatus::NotLoaded),
                    );
                    let mut overlay_timings = ThreadReadTimings::default();
                    let lifecycle_overlay = self
                        .live_thread_lifecycle_overlay(
                            thread_id,
                            thread.lifecycle_status.clone(),
                            &mut overlay_timings,
                        )
                        .await;
                    ListedThreadProjection {
                        thread_id,
                        thread,
                        stored_lifecycle_status,
                        lifecycle_overlay,
                    }
                },
            )
            .await
        } else {
            let stored_threads = stored_threads.into_iter();
            let threads = futures::stream::iter(stored_threads.map(move |mut stored_thread| {
                async move {
                    let thread_id = stored_thread.thread_id;
                    let stored_lifecycle_status = stored_thread.thread_status.take();
                    let (mut thread, history) = thread_from_stored_thread(
                        stored_thread,
                        fallback_provider,
                        &self.config.cwd,
                    );
                    // thread/list lifecycle comes from state DB metadata plus a live
                    // runtime overlay. Persisted rollout history is not a lifecycle
                    // authority for list: repairing from it here makes metadata-only
                    // listing scale with every rollout. thread/read owns the narrow
                    // compatibility repair for legacy stale terminal metadata.
                    thread.lifecycle_status = cold_thread_lifecycle_status(
                        stored_lifecycle_status
                            .as_ref()
                            .unwrap_or(&ThreadLifecycleStatus::NotLoaded),
                    );
                    if history.is_none()
                        && let Ok(history_items) =
                            read_thread_history_items(self.thread_store.as_ref(), thread_id).await
                    {
                        apply_thread_stats_from_rollout_items(&mut thread, &history_items);
                        apply_thread_cache_usage_from_rollout_items(&mut thread, &history_items);
                    }
                    (thread_id, thread, stored_lifecycle_status)
                }
            }))
            .buffered(THREAD_LIST_READ_CONCURRENCY)
            .collect::<Vec<_>>()
            .await;

            collect_bounded_ordered(
                threads,
                THREAD_LIST_READ_CONCURRENCY,
                |(thread_id, thread, stored_lifecycle_status)| async move {
                    let mut overlay_timings = ThreadReadTimings::default();
                    let lifecycle_overlay = self
                        .live_thread_lifecycle_overlay(
                            thread_id,
                            thread.lifecycle_status.clone(),
                            &mut overlay_timings,
                        )
                        .await;
                    ListedThreadProjection {
                        thread_id,
                        thread,
                        stored_lifecycle_status,
                        lifecycle_overlay,
                    }
                },
            )
            .await
        };
        let mut projected_threads = Vec::with_capacity(projections.len());
        let git_info_started = timings.trace_enabled.then(std::time::Instant::now);
        let live_git_info_by_cwd = collect_bounded_ordered(
            select_live_metadata_cwds(projections.iter().map(|projection| {
                (
                    &projection.thread.cwd,
                    projection.lifecycle_overlay.has_live_metadata_evidence,
                )
            })),
            THREAD_LIST_READ_CONCURRENCY,
            |cwd| async move {
                let git_info = live_thread_git_info(&cwd).await;
                (cwd, git_info)
            },
        )
        .await
        .into_iter()
        .collect::<HashMap<_, _>>();
        timings.git_info = git_info_started.map(|started| started.elapsed());
        let live_metadata_thread_ids =
            select_live_metadata_thread_ids(projections.iter().map(|projection| {
                (
                    projection.thread_id,
                    projection.lifecycle_overlay.has_live_metadata_evidence,
                )
            }));
        let mut agent_directory_entries = if live_metadata_thread_ids.is_empty() {
            HashMap::new()
        } else {
            self.thread_directory_metadata_by_thread_id(live_metadata_thread_ids)
                .await
        };

        // Preserve the store row order and keep all writes and notifications
        // serialized. Only the read-only live facts above are collected
        // concurrently.
        #[cfg(debug_assertions)]
        let mut projected_thread_ids = HashSet::with_capacity(projections.len());
        for projection in projections {
            let ListedThreadProjection {
                thread_id,
                mut thread,
                stored_lifecycle_status,
                lifecycle_overlay:
                    LiveThreadLifecycleOverlay {
                        status,
                        has_live_in_progress_turn,
                        has_live_metadata_evidence,
                    },
            } = projection;
            #[cfg(debug_assertions)]
            debug_assert!(
                projected_thread_ids.insert(thread_id),
                "thread/list store rows must have unique thread ids"
            );
            let live_git_info = live_git_info_for_thread(
                &thread.cwd,
                has_live_metadata_evidence,
                &live_git_info_by_cwd,
            );
            set_thread_status_and_interrupt_stale_turns(
                &mut thread,
                status,
                has_live_in_progress_turn,
            );
            self.reconcile_persisted_lifecycle_status(
                thread_id,
                stored_lifecycle_status,
                &thread.lifecycle_status,
            )
            .await;
            let directory_preview = if has_live_metadata_evidence {
                agent_directory_entries
                    .remove(&thread_id)
                    .and_then(|entry| entry.last_task_message)
            } else {
                None
            };
            Self::apply_live_thread_metadata_overlay(
                &mut thread,
                has_live_metadata_evidence,
                directory_preview,
                live_git_info,
            );
            thread.lifecycle_status = settle_list_lifecycle_status(thread.lifecycle_status);
            projected_threads.push(thread);
        }
        projected_threads
    }


    async fn fetch_thread_list_pages(
        &self,
        query: ThreadListQuery,
    ) -> Result<(Vec<StoredThread>, Option<String>), JSONRPCErrorError> {
        let mut cursor_obj = query.cursor.clone();
        let mut last_cursor = cursor_obj.clone();
        let mut remaining = query.requested_page_size;
        let mut items = Vec::with_capacity(query.requested_page_size);
        let mut next_cursor: Option<String> = None;

        while remaining > 0 {
            let page_size = remaining.min(THREAD_LIST_MAX_LIMIT);
            let page = self
                .thread_store
                .list_threads(query.store_params(page_size, cursor_obj.clone()))
                .await
                .map_err(thread_store_list_error)?;

            for item in page
                .items
                .into_iter()
                .filter(|thread| query.accepts_post_store_thread(thread))
                .take(remaining)
            {
                items.push(item);
            }
            remaining = query.requested_page_size.saturating_sub(items.len());

            next_cursor = page.next_cursor;
            if remaining == 0 {
                break;
            }

            let Some(cursor_val) = next_cursor.clone() else {
                break;
            };
            // Break if our pagination would reuse the same cursor again; this avoids
            // an infinite loop when filtering drops everything on the page.
            if last_cursor.as_ref() == Some(&cursor_val) {
                next_cursor = None;
                break;
            }
            last_cursor = Some(cursor_val.clone());
            cursor_obj = Some(cursor_val);
        }

        Ok((items, next_cursor))
    }

    /// Builds the API view for `thread/read` from persisted metadata plus optional live state.
    async fn read_thread_view(
        &self,
        thread_id: ThreadId,
        include_turns: bool,
        timings: &mut ThreadReadTimings,
    ) -> Result<ThreadReadView, ThreadReadViewError> {
        let live_snapshot = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .ok();
        let mut view = if include_turns {
            if let Some(live_snapshot) = live_snapshot.as_ref() {
                if live_snapshot.config_snapshot.ephemeral {
                    return Err(ThreadReadViewError::InvalidRequest(
                        "ephemeral threads do not support includeTurns".to_string(),
                    ));
                }
                let runtime_view = match self
                    .project_runtime_thread_for_read(
                        thread_id,
                        live_snapshot,
                        /*include_turns*/ true,
                        timings,
                    )
                    .await
                {
                    Ok(view) => view,
                    Err(ThreadReadViewError::InvalidRequest(message))
                        if Self::is_include_turns_unavailable_before_first_user_message(
                            &message,
                        ) =>
                    {
                        None
                    }
                    Err(err) => return Err(err),
                };
                let (thread, effective_init_context) = runtime_view.unwrap_or_else(|| {
                    (
                        build_thread_from_live_snapshot(thread_id, live_snapshot),
                        None,
                    )
                });
                ThreadReadView {
                    thread,
                    persisted_items: None,
                    effective_init_context,
                }
            } else if let Some(view) = self
                .load_persisted_thread_for_read(thread_id, include_turns, timings)
                .await?
            {
                // Unloaded thread with turns: load metadata and history together
                // from the ThreadStore.
                view
            } else {
                return Err(ThreadReadViewError::InvalidRequest(format!(
                    "thread not loaded: {thread_id}"
                )));
            }
        } else if let Some(live_snapshot) = live_snapshot.as_ref() {
            let runtime_view = self
                .project_runtime_thread_for_read(thread_id, live_snapshot, include_turns, timings)
                .await?;
            let (thread, effective_init_context) = runtime_view.unwrap_or_else(|| {
                (
                    build_thread_from_live_snapshot(thread_id, live_snapshot),
                    None,
                )
            });
            ThreadReadView {
                thread,
                persisted_items: None,
                effective_init_context,
            }
        } else if let Some(view) = self
            .load_persisted_thread_for_read(thread_id, include_turns, timings)
            .await?
        {
            // Unloaded metadata-only read: recover from persisted durable state.
            view
        } else {
            return Err(ThreadReadViewError::InvalidRequest(format!(
                "thread not loaded: {thread_id}"
            )));
        };

        let lifecycle_started = timings.trace_enabled.then(std::time::Instant::now);
        let LiveThreadLifecycleOverlay {
            status,
            has_live_in_progress_turn,
            ..
        } = self
            .live_thread_lifecycle_overlay(thread_id, view.thread.lifecycle_status.clone(), timings)
            .await;
        let set_status_started = timings.trace_enabled.then(std::time::Instant::now);
        set_thread_status_and_interrupt_stale_turns(
            &mut view.thread,
            status,
            has_live_in_progress_turn,
        );
        if let Some(started) = set_status_started {
            timings.view_overlay_set_status = Some(started.elapsed());
        }
        if let Some(started) = lifecycle_started {
            timings.view_lifecycle_overlay = Some(started.elapsed());
        }
        // Covers the persisted (not-loaded) path too: with no live thread the
        // live runtime reports no running commands, so a stale in-progress item
        // is dropped rather than shown as running.
        let reconcile_started = timings.trace_enabled.then(std::time::Instant::now);
        reconcile_active_command_items_with_live_processes(
            self.live_thread_inspection.as_ref(),
            thread_id,
            &mut view.thread,
        )
        .await;
        if let Some(started) = reconcile_started {
            timings.view_reconcile_commands = Some(started.elapsed());
        }
        // Live-only: reads the session's idle next-turn queue. Cold threads
        // report an empty list, so the field is omitted entirely.
        let pending_input = self
            .live_thread_inspection
            .live_thread_pending_input(thread_id)
            .await;
        if !pending_input.is_empty() {
            view.thread.pending_input = Some(app_server_protocol::ThreadPendingInput {
                count: pending_input.len(),
                items: pending_input
                    .into_iter()
                    .map(|item| app_server_protocol::ThreadPendingInputItem {
                        id: item.id,
                        preview: item.preview,
                        queued_at_ms: item.queued_at_ms,
                    })
                    .collect(),
            });
        }
        Ok(view)
    }

    async fn thread_directory_metadata_by_thread_id(
        &self,
        thread_ids: Vec<ThreadId>,
    ) -> HashMap<ThreadId, thread_service_api::ThreadDirectoryMetadata> {
        self.thread_agent_directory_runtime
            .thread_directory_metadata(thread_ids)
            .await
            .map(|metadata| {
                metadata
                    .into_iter()
                    .map(|entry| (entry.thread_id, entry))
                    .collect()
            })
            .unwrap_or_default()
    }

    fn apply_live_thread_metadata_overlay(
        thread: &mut Thread,
        has_live_metadata_evidence: bool,
        directory_preview: Option<String>,
        live_git_info: Option<ApiGitInfo>,
    ) {
        if !has_live_metadata_evidence {
            return;
        }
        if let Some(preview) = directory_preview.and_then(trim_owned_nonempty) {
            thread.preview = preview;
        }
        if let Some(git_info) = live_git_info {
            thread.git_info = Some(git_info);
        }
        thread.updated_at = live_overlay_updated_at(thread.updated_at);
    }

    async fn live_thread_lifecycle_overlay(
        &self,
        thread_id: ThreadId,
        stored_status: ThreadLifecycleStatus,
        timings: &mut ThreadReadTimings,
    ) -> LiveThreadLifecycleOverlay {
        let is_loaded_started = timings.trace_enabled.then(std::time::Instant::now);
        let is_loaded = self
            .live_thread_inspection
            .is_live_thread_loaded(thread_id)
            .await;
        if let Some(started) = is_loaded_started {
            timings.view_overlay_is_loaded = Some(started.elapsed());
        }
        if !is_loaded {
            return LiveThreadLifecycleOverlay::new(
                cold_thread_lifecycle_status(&stored_status),
                false,
                false,
            );
        }
        let agent_status_started = timings.trace_enabled.then(std::time::Instant::now);
        let live_agent_status = self
            .thread_lifecycle_runtime
            .live_thread_agent_status(thread_id)
            .await
            .ok();
        if let Some(started) = agent_status_started {
            timings.view_overlay_agent_status = Some(started.elapsed());
        }
        let runtime_status_started = timings.trace_enabled.then(std::time::Instant::now);
        let runtime_status = self
            .thread_lifecycle_runtime
            .live_thread_runtime_status(thread_id)
            .await
            .ok();
        if let Some(started) = runtime_status_started {
            timings.view_overlay_runtime_status = Some(started.elapsed());
        }
        let watch_status_started = timings.trace_enabled.then(std::time::Instant::now);
        let watch_status = self
            .thread_watch_manager
            .loaded_status_for_thread(&thread_id.to_string())
            .await;
        if let Some(started) = watch_status_started {
            timings.view_overlay_watch_status = Some(started.elapsed());
        }
        let active_turn_started = timings.trace_enabled.then(std::time::Instant::now);
        let has_live_in_progress_turn = matches!(
            runtime_status,
            Some(thread_service_api::ThreadRuntimeStatus::Active)
        ) || self.has_active_in_progress_turn(thread_id).await;
        if let Some(started) = active_turn_started {
            timings.view_overlay_active_turn = Some(started.elapsed());
        }
        live_thread_lifecycle_overlay_from_facts(
            stored_status,
            watch_status,
            live_agent_status.as_ref(),
            runtime_status,
            has_live_in_progress_turn,
        )
    }

    fn is_include_turns_unavailable_before_first_user_message(message: &str) -> bool {
        message.contains("includeTurns is unavailable before first user message")
    }

    pub(super) async fn active_in_progress_turn_snapshot(
        &self,
        thread_id: ThreadId,
    ) -> Option<Turn> {
        let thread_state = self.thread_state_manager.thread_state(thread_id).await;
        let state = thread_state.lock().await;
        state.active_in_progress_turn_snapshot()
    }

    /// Reports whether an in-progress turn exists without cloning its payload.
    pub(super) async fn has_active_in_progress_turn(&self, thread_id: ThreadId) -> bool {
        let thread_state = self.thread_state_manager.thread_state(thread_id).await;
        let state = thread_state.lock().await;
        state.has_active_in_progress_turn()
    }

    async fn load_persisted_thread_for_read(
        &self,
        thread_id: ThreadId,
        include_turns: bool,
        timings: &mut ThreadReadTimings,
    ) -> Result<Option<ThreadReadView>, ThreadReadViewError> {
        let fallback_provider = self.config.model_provider_id.as_str();
        let store_read_started = timings.trace_enabled.then(std::time::Instant::now);
        match self
            .thread_store
            .read_thread(StoreReadThreadParams {
                thread_id,
                include_archived: true,
                // `thread/read` restores usage snapshots from rollout events even when
                // callers only request metadata.
                include_history: true,
            })
            .await
        {
            Ok(stored_thread) => {
                if let Some(started) = store_read_started {
                    timings.view_store_read = Some(started.elapsed());
                }
                let from_stored_started = timings.trace_enabled.then(std::time::Instant::now);
                let stored_lifecycle_status = stored_thread.thread_status.clone();
                let (mut thread, mut history) =
                    thread_from_stored_thread(stored_thread, fallback_provider, &self.config.cwd);
                let legacy_init_context_facts = history
                    .as_mut()
                    .map(|history| {
                        thread_service::legacy_init_context::project_legacy_init_context(
                            &mut history.items,
                        )
                    })
                    .unwrap_or_default();
                let effective_init_context = history
                    .as_ref()
                    .and_then(|history| effective_init_context_from_display_items(&history.items));
                if let Some(started) = from_stored_started {
                    timings.view_thread_from_stored = Some(started.elapsed());
                }
                thread.lifecycle_status = cold_thread_lifecycle_status(
                    stored_lifecycle_status
                        .as_ref()
                        .unwrap_or(&thread.lifecycle_status),
                );
                let subscriptions_started = timings.trace_enabled.then(std::time::Instant::now);
                let subscriptions = self
                    .thread_store
                    .read_thread_subscriptions_with_history(
                        thread_id,
                        /*include_archived*/ true,
                        history.as_ref().map(|history| history.items.as_slice()),
                    )
                    .await
                    .map_err(|err| {
                        ThreadReadViewError::Internal(format!(
                            "failed to read persisted thread subscriptions: {err}"
                        ))
                    })?
                    .unwrap_or_default();
                thread.active_subscription_items = Some(
                    active_subscription_items_from_rollout_items(&subscriptions, &[]),
                );
                if let Some(started) = subscriptions_started {
                    timings.view_subscriptions = Some(started.elapsed());
                }
                if include_turns && let Some(history) = history.as_ref() {
                    let recover_started = timings.trace_enabled.then(std::time::Instant::now);
                    let recovered_compaction = if let Some(path) = thread.path.as_deref() {
                        recover_cold_read_compaction_fact(&history.items, path, thread_id)
                            .await
                            .map_err(|err| {
                                ThreadReadViewError::Internal(format!(
                                    "failed to recover compaction context from rollout lineage for thread {thread_id}: {err}"
                                ))
                            })?
                    } else {
                        None
                    };
                    if let Some(started) = recover_started {
                        timings.view_recover_compaction = Some(started.elapsed());
                    }
                    let populate_started = timings.trace_enabled.then(std::time::Instant::now);
                    populate_thread_turns_for_persisted_read_timed(
                        &mut thread,
                        &history.items,
                        Some(&mut *timings),
                    );
                    if let Some(started) = populate_started {
                        timings.view_populate_turns = Some(started.elapsed());
                    }
                    let restore_started = timings.trace_enabled.then(std::time::Instant::now);
                    if let Some(compaction) = recovered_compaction.as_ref() {
                        restore_cold_read_compaction_fact(&mut thread, compaction);
                    }
                    restore_legacy_init_context_display_fact(
                        &mut thread,
                        &legacy_init_context_facts,
                        effective_init_context
                            .as_ref()
                            .map(|context| context.id.as_str()),
                        effective_init_context
                            .as_ref()
                            .map(|context| context.effective_from_turn_id.as_str()),
                    );
                    if let Some(started) = restore_started {
                        timings.view_restore_facts = Some(started.elapsed());
                    }
                }
                set_thread_status_and_interrupt_stale_turns(
                    &mut thread,
                    ThreadLifecycleStatus::NotLoaded,
                    false,
                );
                self.reconcile_persisted_lifecycle_status(
                    thread_id,
                    stored_lifecycle_status,
                    &thread.lifecycle_status,
                )
                .await;
                Ok(Some(ThreadReadView {
                    thread,
                    effective_init_context,
                    persisted_items: history.map(|history| history.items),
                }))
            }
            Err(ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            }) if missing_thread_id == thread_id => Ok(None),
            Err(err @ ThreadStoreError::RolloutNotFound { .. }) => {
                Err(ThreadReadViewError::InvalidRequest(err.to_string()))
            }
            Err(ThreadStoreError::ThreadNotFound {
                thread_id: missing_thread_id,
            }) if missing_thread_id == thread_id => Ok(None),
            Err(ThreadStoreError::InvalidRequest { message }) => {
                Err(ThreadReadViewError::InvalidRequest(message))
            }
            Err(err) => Err(ThreadReadViewError::Internal(format!(
                "failed to read thread: {err}"
            ))),
        }
    }

    async fn project_runtime_thread_for_read(
        &self,
        thread_id: ThreadId,
        live_snapshot: &thread_service_api::LiveThreadSnapshot,
        include_turns: bool,
        timings: &mut ThreadReadTimings,
    ) -> Result<Option<(Thread, Option<EffectiveInitContext>)>, ThreadReadViewError> {
        let display_snapshot_started = timings.trace_enabled.then(std::time::Instant::now);
        let mut display_snapshot = self
            .live_thread_history
            .live_thread_display_snapshot(thread_id)
            .await
            .map_err(|err| {
                ThreadReadViewError::Internal(format!(
                    "failed to read authoritative live thread display snapshot: {err}"
                ))
            })?;
        if let Some(started) = display_snapshot_started {
            timings.view_live_display_snapshot = Some(started.elapsed());
        }
        let shared_items: Vec<&RolloutItem> = display_snapshot
            .items
            .iter()
            .map(std::convert::AsRef::as_ref)
            .collect();
        // The compatibility upgrade mutates legacy TurnContext snapshots in
        // place. Recent rollouts never need it, so only materialize when the
        // read-only probe proves an upgrade is required.
        let legacy_upgrade_probe_started = timings.trace_enabled.then(std::time::Instant::now);
        let legacy_upgrade_needed =
            thread_service::legacy_init_context::legacy_init_context_needs_upgrade(&shared_items);
        if let Some(started) = legacy_upgrade_probe_started {
            timings.view_legacy_upgrade_probe = Some(started.elapsed());
        }
        let legacy_init_context_facts = if legacy_upgrade_needed {
            let materialize_started = timings.trace_enabled.then(std::time::Instant::now);
            let mut owned = materialize_display_items(display_snapshot.items);
            if let Some(started) = materialize_started {
                timings.view_materialize_items = Some(started.elapsed());
            }
            let facts =
                thread_service::legacy_init_context::project_legacy_init_context(&mut owned);
            display_snapshot.items = owned.into_iter().map(std::sync::Arc::new).collect();
            facts
        } else {
            Vec::new()
        };
        let effective_init_context_started = timings.trace_enabled.then(std::time::Instant::now);
        let effective_init_context = {
            let shared_items: Vec<&RolloutItem> = display_snapshot
                .items
                .iter()
                .map(std::convert::AsRef::as_ref)
                .collect();
            effective_init_context_from_display_item_refs(&shared_items)
        };
        if let Some(started) = effective_init_context_started {
            timings.view_effective_init_context = Some(started.elapsed());
        }
        // The legacy upgrade above rewrites `display_snapshot.items` in place
        // without advancing the revision, so that (rare) path must not reuse a
        // projection keyed on the pre-upgrade revision. An empty fact list
        // means no upgrade ran, so the snapshot still matches its revision and
        // the projection can be cached.
        let display_items_revision = display_revision_for_projection(
            legacy_init_context_facts.is_empty(),
            display_snapshot.items_revision,
        );
        let project_snapshots_started = timings.trace_enabled.then(std::time::Instant::now);
        let mut thread = project_thread_from_runtime_snapshots_at_revision(
            thread_id,
            live_snapshot,
            display_snapshot,
            include_turns,
            display_items_revision,
            Some(timings),
        );
        if let Some(started) = project_snapshots_started {
            timings.view_project_snapshots = Some(started.elapsed());
        }
        if include_turns {
            restore_legacy_init_context_display_fact(
                &mut thread,
                &legacy_init_context_facts,
                effective_init_context
                    .as_ref()
                    .map(|context| context.id.as_str()),
                effective_init_context
                    .as_ref()
                    .map(|context| context.effective_from_turn_id.as_str()),
            );
        }
        reconcile_active_command_items_with_live_processes(
            self.live_thread_inspection.as_ref(),
            thread_id,
            &mut thread,
        )
        .await;
        Ok(Some((thread, effective_init_context)))
    }

    async fn reconcile_persisted_lifecycle_status(
        &self,
        thread_id: ThreadId,
        stored_status: Option<ThreadLifecycleStatus>,
        authoritative_status: &ThreadLifecycleStatus,
    ) {
        let stored_status = stored_status.unwrap_or(ThreadLifecycleStatus::NotLoaded);
        if stored_status == *authoritative_status {
            return;
        }

        if let Some(state_db) = self.state_db.as_ref() {
            let persisted_status =
                crate::thread_status::persistable_thread_lifecycle_status(authoritative_status);
            if let Err(err) = state_db
                .set_thread_status(thread_id, persisted_status)
                .await
            {
                tracing::warn!(
                    thread_id = %thread_id,
                    "failed to reconcile authoritative thread lifecycle status: {err}"
                );
            }
        }

        self.outgoing
            .send_server_notification(ServerNotification::ThreadStatusChanged(
                ThreadStatusChangedNotification {
                    thread_id: thread_id.to_string(),
                    lifecycle_status: authoritative_status.clone(),
                },
            ))
            .await;
    }

    pub(super) async fn thread_turns_list_response_inner(
        &self,
        params: ThreadTurnsListParams,
    ) -> Result<ThreadTurnsListResponse, JSONRPCErrorError> {
        let ThreadTurnsListParams {
            thread_id,
            cursor,
            limit,
            sort_direction,
            items_view,
        } = params;
        let items_view = items_view.unwrap_or(TurnItemsView::Summary);

        let thread_uuid = parse_thread_id(&thread_id)?;

        let items = self
            .load_thread_turns_list_history(thread_uuid)
            .await
            .map_err(thread_read_view_error)?;
        // This API optimizes network transfer by letting clients page through a
        // thread's turns incrementally, but it still replays the entire rollout on
        // every request. Rollback and compaction events can change earlier turns, so
        // the server has to rebuild the full turn list until turn metadata is indexed
        // separately.
        let mut turns = if self
            .live_thread_inspection
            .is_live_thread_loaded(thread_uuid)
            .await
        {
            let mut turns =
                build_display_turns_from_owned_rollout_items_for_thread(items, thread_uuid);
            prune_turns_to_latest_compaction_boundary(&mut turns);
            place_compaction_initialization_after_summary(&mut turns);
            turns
        } else {
            let live_agent_status = self
                .thread_lifecycle_runtime
                .live_thread_agent_status(thread_uuid)
                .await
                .ok();
            let loaded_status = self
                .thread_watch_manager
                .loaded_status_for_thread(&thread_uuid.to_string())
                .await;
            reconstruct_thread_turns_for_turns_list_owned_for_thread(
                items,
                thread_uuid,
                loaded_status,
                matches!(live_agent_status, Some(AgentStatus::Running)),
                None,
            )
        };
        turns.retain(|turn| !is_active_subscriptions_turn(turn) && !is_active_commands_turn(turn));
        project_thread_turn_items_view(&mut turns, items_view);
        let page = paginate_thread_turns(
            turns,
            cursor.as_deref(),
            limit,
            sort_direction.unwrap_or(SortDirection::Desc),
        )?;
        Ok(ThreadTurnsListResponse {
            data: page.turns,
            next_cursor: page.next_cursor,
            backwards_cursor: page.backwards_cursor,
        })
    }

    pub(super) async fn load_thread_turns_list_history(
        &self,
        thread_id: ThreadId,
    ) -> Result<Vec<RolloutItem>, ThreadReadViewError> {
        if let Some(live_snapshot) = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .ok()
        {
            if live_snapshot.config_snapshot.ephemeral {
                return Err(ThreadReadViewError::InvalidRequest(
                    "ephemeral threads do not support thread/turns/list".to_string(),
                ));
            }
            return self
                .live_thread_history
                .live_thread_display_snapshot(thread_id)
                .await
                .map(|snapshot| materialize_display_items(snapshot.items))
                .map_err(|err| {
                    ThreadReadViewError::Internal(format!(
                        "failed to read authoritative live thread display snapshot: {err}"
                    ))
                });
        }

        match read_thread_history_items(self.thread_store.as_ref(), thread_id).await {
            Ok(items) => return Ok(items),
            Err(ThreadStoreError::RolloutNotFound {
                thread_id: missing_thread_id,
            }) if missing_thread_id == thread_id => {}
            Err(err @ ThreadStoreError::RolloutNotFound { .. }) => {
                return Err(ThreadReadViewError::InvalidRequest(err.to_string()));
            }
            Err(ThreadStoreError::ThreadNotFound {
                thread_id: missing_thread_id,
            }) if missing_thread_id == thread_id => {}
            Err(ThreadStoreError::InvalidRequest { message }) => {
                return Err(ThreadReadViewError::InvalidRequest(message));
            }
            Err(err) => {
                return Err(ThreadReadViewError::Internal(format!(
                    "failed to read thread: {err}"
                )));
            }
        }

        let live_snapshot = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
            .map_err(|_| {
                ThreadReadViewError::InvalidRequest(format!("thread not loaded: {thread_id}"))
            })?;
        if live_snapshot.config_snapshot.ephemeral {
            return Err(ThreadReadViewError::InvalidRequest(
                "ephemeral threads do not support thread/turns/list".to_string(),
            ));
        }

        self.live_thread_history
            .live_thread_display_snapshot(thread_id)
            .await
            .map(|snapshot| materialize_display_items(snapshot.items))
            .map_err(|err| {
                ThreadReadViewError::Internal(format!(
                    "failed to read authoritative live thread display snapshot: {err}"
                ))
            })
    }

    pub(crate) fn thread_created_receiver(&self) -> broadcast::Receiver<ThreadCreatedEvent> {
        self.thread_lifecycle_runtime.subscribe_thread_created()
    }

    pub(crate) async fn connection_initialized(
        &self,
        connection_id: ConnectionId,
        capabilities: ConnectionCapabilities,
    ) {
        self.thread_state_manager
            .connection_initialized(connection_id, capabilities)
            .await;
    }

    pub(crate) async fn connection_closed(&self, connection_id: ConnectionId) {
        let thread_ids = self
            .thread_state_manager
            .remove_connection(connection_id)
            .await;

        for thread_id in thread_ids {
            if !self
                .live_thread_inspection
                .is_live_thread_loaded(thread_id)
                .await
            {
                // Reconcile stale app-server bookkeeping when the thread has already been
                // removed from the core manager.
                self.finalize_thread_teardown(thread_id).await;
            }
        }
    }

    pub(crate) fn subscribe_running_assistant_turn_count(&self) -> watch::Receiver<usize> {
        self.thread_watch_manager.subscribe_running_turn_count()
    }

    /// Best-effort: ensure initialized connections are subscribed to this thread.
    pub(crate) async fn try_attach_thread_listener(
        &self,
        thread_id: ThreadId,
        connection_ids: Vec<ConnectionId>,
    ) {
        if let Ok(live_snapshot) = self
            .live_thread_inspection
            .live_thread_snapshot(thread_id)
            .await
        {
            let loaded_thread = build_thread_from_live_snapshot(thread_id, &live_snapshot);
            self.thread_watch_manager
                .upsert_thread_silently(loaded_thread)
                .await;
        }

        for connection_id in connection_ids {
            log_listener_attach_result(
                self.ensure_conversation_listener(thread_id, connection_id)
                    .await,
                thread_id,
                connection_id,
                "thread",
            );
        }
    }
}

fn effective_init_context_from_display_items(
    items: &[RolloutItem],
) -> Option<EffectiveInitContext> {
    let borrowed: Vec<&RolloutItem> = items.iter().collect();
    effective_init_context_from_display_item_refs(&borrowed)
}

fn effective_init_context_from_display_item_refs(
    items: &[&RolloutItem],
) -> Option<EffectiveInitContext> {
    let mut turn_contexts: Vec<(String, Option<String>)> = Vec::new();
    for item in items {
        let item = *item;
        match item {
            RolloutItem::EventMsg(EventMsg::TurnStarted(event)) => {
                if !event.turn_id.is_empty()
                    && !turn_contexts
                        .iter()
                        .any(|(turn_id, _)| turn_id == &event.turn_id)
                {
                    turn_contexts.push((event.turn_id.clone(), None));
                }
            }
            RolloutItem::TurnContext(context) => {
                let Some(turn_id) = context
                    .turn_id
                    .as_deref()
                    .filter(|turn_id| !turn_id.is_empty())
                else {
                    continue;
                };
                let context_id = context.init_context_snapshot.as_ref().and_then(|snapshot| {
                    let display_item = snapshot.prepared_display_item.as_ref()?;
                    if display_item.id.is_empty()
                        || !matches!(
                            display_item.kind.as_ref(),
                            Some(
                                protocol::items::InjectedContextKind::Initialization
                                    | protocol::items::InjectedContextKind::CompactionBoundary
                            )
                        )
                        || snapshot
                            .assembly
                            .as_ref()
                            .is_some_and(|assembly| assembly.id != display_item.id)
                    {
                        return None;
                    }
                    Some(display_item.id.clone())
                });
                if let Some((_, existing_context_id)) = turn_contexts
                    .iter_mut()
                    .rev()
                    .find(|(existing_turn_id, _)| existing_turn_id == turn_id)
                {
                    if context_id.is_some() {
                        *existing_context_id = context_id;
                    }
                } else {
                    turn_contexts.push((turn_id.to_string(), context_id));
                }
            }
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(event)) => {
                let rollback_count = usize::try_from(event.num_turns).unwrap_or(usize::MAX);
                turn_contexts.truncate(turn_contexts.len().saturating_sub(rollback_count));
            }
            _ => {}
        }
    }

    let mut effective: Option<EffectiveInitContext> = None;
    for (turn_id, context_id) in turn_contexts {
        if let Some(context_id) = context_id {
            update_effective_init_context(&mut effective, &context_id, &turn_id);
        }
    }
    effective
}

fn update_effective_init_context(
    effective: &mut Option<EffectiveInitContext>,
    id: &str,
    turn_id: &str,
) {
    if effective.as_ref().is_none_or(|current| current.id != id) {
        *effective = Some(EffectiveInitContext {
            id: id.to_string(),
            effective_from_turn_id: turn_id.to_string(),
        });
    }
}

pub(crate) fn runtime_restart_history(
    items: &[RolloutItem],
) -> Vec<app_server_protocol::RuntimeRestartHistoryEvent> {
    use app_server_protocol::RuntimeRestartHistoryEvent;
    use app_server_protocol::RuntimeRestartHistoryEventType;

    items
        .iter()
        .filter_map(|item| {
            let RolloutItem::EventMsg(event) = item else {
                return None;
            };
            let projected = match event {
                EventMsg::TurnAborted(event) => {
                    let protocol::protocol::TurnAbortReason::Interrupted =
                        &event.reason
                    else {
                        return None;
                    };
                    RuntimeRestartHistoryEvent {
                        event_type: RuntimeRestartHistoryEventType::Interruption,
                        turn_id: Some(event.turn_id.clone()?),
                        message: None,
                    }
                }
                EventMsg::TurnStarted(event) => RuntimeRestartHistoryEvent {
                    event_type: RuntimeRestartHistoryEventType::TurnStarted,
                    turn_id: Some(event.turn_id.clone()),
                    message: None,
                },
                EventMsg::UserMessage(event) => RuntimeRestartHistoryEvent {
                    event_type: RuntimeRestartHistoryEventType::UserMessage,
                    turn_id: None,
                    message: Some(event.message.clone()),
                },
                _ => return None,
            };
            Some(projected)
        })
        .collect()
}

/// Reads the narrow restart-history projection, falling back to a full store
/// read for stores that do not implement it.
async fn read_persisted_history(
    thread_store: &dyn ThreadStore,
    thread_uuid: ThreadId,
) -> Result<Vec<RolloutItem>, ThreadStoreError> {
    match thread_store.read_restart_history_items(thread_uuid).await {
        Ok(items) => Ok(items),
        Err(ThreadStoreError::Unsupported { .. }) => {
            read_thread_history_items(thread_store, thread_uuid).await
        }
        Err(err) => Err(err),
    }
}

/// Restart history for a live read, cached against a cheap stat of the segment
/// the read would use.
///
/// Any inability to stat the rollout (no path, missing file) falls back to the
/// uncached read so the cache can never turn a readable thread into a failed
/// one.
async fn read_live_restart_history_cached(
    thread_store: &dyn ThreadStore,
    thread_uuid: ThreadId,
    rollout_path: Option<&Path>,
) -> Result<Vec<app_server_protocol::RuntimeRestartHistoryEvent>, ThreadStoreError> {
    read_live_restart_history_cached_with(
        restart_history_cache::shared(),
        thread_store,
        thread_uuid,
        rollout_path,
    )
    .await
}

/// [`read_live_restart_history_cached`] against an explicit cache, so tests can
/// observe hit/miss behaviour without touching the process-wide instance.
async fn read_live_restart_history_cached_with(
    cache: &restart_history_cache::RestartHistoryCache,
    thread_store: &dyn ThreadStore,
    thread_uuid: ThreadId,
    rollout_path: Option<&Path>,
) -> Result<Vec<app_server_protocol::RuntimeRestartHistoryEvent>, ThreadStoreError> {
    let uncached = || async {
        read_persisted_history(thread_store, thread_uuid)
            .await
            .map(|items| runtime_restart_history(&items))
    };
    let Some(rollout_path) = rollout_path else {
        return uncached().await;
    };
    let Ok(key) = restart_history_cache::key_for_rollout_path(rollout_path).await else {
        return uncached().await;
    };
    let cached = cache
        .get_or_compute(thread_uuid, key, || async {
            // The cache only distinguishes "built" from "not built"; the real
            // store error is re-raised by the uncached fallback below.
            let items = read_persisted_history(thread_store, thread_uuid)
                .await
                .map_err(|err| std::io::Error::other(err.to_string()))?;
            Ok(runtime_restart_history(&items))
        })
        .await;
    match cached {
        Some(events) => Ok(events.as_ref().clone()),
        None => uncached().await,
    }
}

/// Materializes a shared display snapshot into owned rollout items.
///
/// Only the last strong reference is unwrapped without copying; otherwise each
/// payload is cloned, matching the previous `Vec<RolloutItem>` behavior for
/// callers that need owned items (turns list, resume, rollback).
pub(in crate::request_processors) fn materialize_display_items(
    items: Vec<std::sync::Arc<RolloutItem>>,
) -> Vec<RolloutItem> {
    items
        .into_iter()
        .map(std::sync::Arc::unwrap_or_clone)
        .collect()
}

pub(crate) fn project_thread_from_runtime_snapshots(
    thread_id: ThreadId,
    live_snapshot: &thread_service_api::LiveThreadSnapshot,
    display_snapshot: thread_service_api::LiveThreadDisplaySnapshot,
    include_turns: bool,
) -> Thread {
    project_thread_from_runtime_snapshots_at_revision(
        thread_id,
        live_snapshot,
        display_snapshot,
        include_turns,
        /*display_items_revision*/ None,
        /*timings*/ None,
    )
}

/// The display revision `thread/read` may key its projection cache on.
///
/// `None` means "the items no longer match `items_revision`". That is exactly
/// the case after the legacy init-context upgrade rewrote them in place, so the
/// upgrade path must stay uncached while every other read is cacheable.
pub(crate) fn display_revision_for_projection(
    items_match_revision: bool,
    items_revision: u64,
) -> Option<u64> {
    items_match_revision.then_some(items_revision)
}

/// [`project_thread_from_runtime_snapshots`] with an explicit display revision.
///
/// `thread/read` passes the revision of the snapshot it just read so the turn
/// projection can be reused across reads. Other callers pass `None` and get
/// the unchanged behavior.
pub(crate) fn project_thread_from_runtime_snapshots_at_revision(
    thread_id: ThreadId,
    live_snapshot: &thread_service_api::LiveThreadSnapshot,
    display_snapshot: thread_service_api::LiveThreadDisplaySnapshot,
    include_turns: bool,
    display_items_revision: Option<u64>,
    timings: Option<&mut ThreadReadTimings>,
) -> Thread {
    // Only the `thread/read` live path passes timings; the other callers pass
    // `None` and read no clock. Each lap below is `None` unless tracing is on,
    // so a normal install never touches the clock.
    let trace = timings
        .as_ref()
        .is_some_and(|timings| timings.trace_enabled);
    let thread_service_api::LiveThreadDisplaySnapshot {
        cache_usage,
        items,
        token_usage,
        context_usage,
        active_subscription_events_start,
        presentation,
        items_revision: _,
    } = display_snapshot;
    // Each lap below takes `elapsed()` immediately after its own work so the
    // value is that segment alone, not "start of this segment to function end".
    let build_thread_started = trace.then(std::time::Instant::now);
    let mut thread = build_thread_from_live_snapshot(thread_id, live_snapshot);
    let build_thread_elapsed = build_thread_started.map(|started| started.elapsed());
    let presentation_started = trace.then(std::time::Instant::now);
    thread.forked_from_id = presentation.forked_from_id.map(|id| id.to_string());
    thread.preview = presentation.preview;
    thread.name = presentation.name;
    thread.created_at = presentation.created_at;
    thread.updated_at = presentation.updated_at;
    thread.cli_version = presentation.cli_version;
    thread.git_info = presentation.git_info.map(|info| ApiGitInfo {
        sha: info.commit_hash.map(|sha| sha.0),
        branch: info.branch,
        origin_url: info.repository_url,
    });
    thread.skills = presentation.skills.into_iter().map(Into::into).collect();
    let presentation_elapsed = presentation_started.map(|started| started.elapsed());
    let stats_started = trace.then(std::time::Instant::now);
    let borrowed: Vec<&RolloutItem> = items.iter().map(std::convert::AsRef::as_ref).collect();
    apply_thread_stats_from_rollout_item_refs(&mut thread, &borrowed);
    let stats_elapsed = stats_started.map(|started| started.elapsed());
    let subscriptions_started = trace.then(std::time::Instant::now);
    thread.active_command_items = None;
    let active_subscriptions = active_subscription_events_start
        .checked_sub(1)
        .and_then(|index| items.get(index))
        .and_then(|item| match item.as_ref() {
            RolloutItem::SessionMeta(meta) => meta.meta.subscriptions.as_deref(),
            _ => None,
        })
        .unwrap_or_default();
    let subscription_events = items
        .get(active_subscription_events_start..)
        .unwrap_or_default();
    let subscription_events: Vec<&RolloutItem> = subscription_events
        .iter()
        .map(std::convert::AsRef::as_ref)
        .collect();
    let active_subscription_items =
        active_subscription_items_from_rollout_items(active_subscriptions, &subscription_events);
    let subscriptions_elapsed = subscriptions_started.map(|started| started.elapsed());
    let turns_started = trace.then(std::time::Instant::now);
    // Cached-path `include_turns` turns, cloned right after the lookup is timed
    // but *before* `apply_active_command_items_from_projected_thread` runs (that
    // step reads `thread.turns` to find in-progress commands). Cloning in its
    // own window keeps `view_proj_turns` to the lookup alone while still
    // letting `view_proj_turns_copy` measure the real deep copy.
    let mut pending_copy: Option<std::sync::Arc<Vec<app_server_protocol::Turn>>> = None;
    let mut turns_copy_elapsed: Option<std::time::Duration> = None;
    let mut turns_clear_elapsed: Option<std::time::Duration> = None;
    let requested_thread_id = ThreadId::from_string(&thread.id).ok();
    // `thread/read` supplies a display revision and reuses the cached turns;
    // the other callers (start/resume/fork) pass 0 and behave as before.
    //
    // The cached path splits the lookup from the clone so the `include_turns`
    // deep copy can be timed as its own lap (`view_proj_turns_copy`) instead of
    // being folded into `view_proj_turns`. The uncached callers populate
    // `thread.turns` inline as before, so `view_proj_turns_copy` is only
    // reported on the cached path.
    let turns_cache_hit = if let Some(revision) = display_items_revision {
        match super::turn_projection_cache::projected_display_turns_cached(
            &thread,
            &items,
            requested_thread_id,
            revision,
        ) {
            Some((turns, cache_hit)) => {
                if include_turns {
                    pending_copy = Some(turns);
                }
                // `include_turns=false` does not put the projected turns into
                // the response: `thread.turns` stays the empty vec
                // `build_thread_from_live_snapshot` produced (the tail lap's
                // clear is a no-op). The projection is NOT wasted, though — on
                // a miss `projected_display_turns_cached` publishes the result
                // into the revision-keyed cache, which is what lets the
                // immediately-following `include_turns=true` read on the same
                // thread+revision hit. Do not "optimize" this by skipping the
                // build for `!include_turns`: that would turn those true-read
                // hits into full rebuilds (the build cost just moves onto the
                // true read; net ~0, but true-read latency regresses).
                Some(cache_hit)
            }
            None => {
                // No cache key (no thread id): fall back to a direct build.
                let projected = populate_projected_display_turns_from_shared_rollout_items(
                    &mut thread,
                    &borrowed,
                    requested_thread_id,
                );
                if !projected {
                    let owned: Vec<RolloutItem> = items
                        .iter()
                        .map(|item| std::sync::Arc::unwrap_or_clone(std::sync::Arc::clone(item)))
                        .collect();
                    populate_projected_display_turns_from_owned_rollout_items(&mut thread, owned);
                }
                None
            }
        }
    } else {
        let projected = populate_projected_display_turns_from_shared_rollout_items(
            &mut thread,
            &borrowed,
            requested_thread_id,
        );
        if !projected {
            let owned: Vec<RolloutItem> = items
                .into_iter()
                .map(std::sync::Arc::unwrap_or_clone)
                .collect();
            populate_projected_display_turns_from_owned_rollout_items(&mut thread, owned);
        }
        None
    };
    let turns_elapsed = turns_started.map(|started| started.elapsed());
    // Materialize the cached turns now — before active-command projection, which
    // scans `thread.turns` for in-progress commands.
    if let Some(turns) = pending_copy {
        let copy_started = trace.then(std::time::Instant::now);
        thread.turns = turns.as_ref().clone();
        turns_copy_elapsed = copy_started.map(|started| started.elapsed());
    }
    let active_commands_started = trace.then(std::time::Instant::now);
    thread.active_subscription_items = Some(active_subscription_items);
    apply_active_command_items_from_projected_thread(&mut thread);
    let active_commands_elapsed = active_commands_started.map(|started| started.elapsed());
    if let Some(token_usage) = token_usage.map(Into::into) {
        thread.token_usage = Some(token_usage);
    }
    thread.context_usage = context_usage.map(Into::into);
    thread.cache_usage = cache_usage;
    let turns_tail_started = trace.then(std::time::Instant::now);
    if !include_turns {
        thread.turns.clear();
        turns_clear_elapsed = turns_tail_started.map(|started| started.elapsed());
    }
    if let Some(timings) = timings {
        timings.view_proj_build_thread = build_thread_elapsed;
        timings.view_proj_presentation = presentation_elapsed;
        timings.view_proj_stats = stats_elapsed;
        timings.view_proj_subscriptions = subscriptions_elapsed;
        timings.view_proj_turns = turns_elapsed;
        timings.view_proj_active_commands = active_commands_elapsed;
        timings.view_proj_turns_copy = turns_copy_elapsed;
        timings.view_proj_turns_clear = turns_clear_elapsed;
        // Only record the hit/miss observation while tracing: it is a
        // diagnostic field, so a normal install must emit nothing for it.
        if trace {
            timings.view_proj_turns_cache_hit = turns_cache_hit;
        }
    }
    thread
}

fn is_unknown_agent_type_resume_error(err: &JSONRPCErrorError) -> bool {
    err.code == crate::error_code::INVALID_REQUEST_ERROR_CODE
        && err.message.starts_with("unknown agent_type ")
}

async fn collect_bounded_ordered<I, F, Fut, T>(items: I, limit: usize, collect: F) -> Vec<T>
where
    I: IntoIterator,
    F: FnMut(I::Item) -> Fut,
    Fut: Future<Output = T>,
{
    debug_assert!(limit > 0);
    futures::stream::iter(items)
        .map(collect)
        .buffered(limit)
        .collect()
        .await
}

/// Resolves, for every listed thread that stores an `agent_role`, whether that
/// role exists in the config for the thread's own cwd. `thread/read` already
/// refuses to auto-resume an unresolvable stored role (it falls back to a
/// persisted read-only view), so restart recovery must not treat such a thread
/// as a candidate: `turn/start` would fail with `unknown agent_type` on every
/// startup until the role definition is fixed.
///
/// Only threads with a stored role trigger a config load, and configs are
/// loaded once per distinct cwd. The distinct-cwd loads run with bounded
/// concurrency: each one reads only its own cwd's layer stack, and the shared
/// loader state is read-only or internally synchronized, so distinct cwds are
/// independent. Results are re-assembled in input order, so the map contents
/// (and therefore every `agent_role_known` verdict) are identical to the
/// previous serial loop. A load failure degrades to "unknown" (absent from the
/// map) rather than gating recovery, matching the existing conservative
/// behavior for rows whose config cannot be read.
///
/// This checks only `thread.cwd`. `turn/start` additionally retries the
/// persisted-metadata and history cwds when a role does not resolve, so in the
/// rare case where those diverge and the role is defined only in one of them,
/// this gate can skip a resume that would otherwise succeed on a later
/// candidate. In practice `thread.cwd` is derived from the stored thread cwd
/// and they agree.
async fn restart_recovery_agent_role_known(
    config_manager: &ConfigManager,
    threads: &[Thread],
) -> HashMap<String, bool> {
    // Group `(thread_id, role)` by cwd, preserving first-seen cwd order. Only
    // threads that store a role contribute, so a cwd with no roled thread is
    // never loaded.
    let mut roles_by_cwd: Vec<(PathBuf, Vec<(String, String)>)> = Vec::new();
    let mut cwd_index: HashMap<PathBuf, usize> = HashMap::new();
    for thread in threads {
        let Some(role) = thread.agent_role.as_deref() else {
            continue;
        };
        let cwd = thread.cwd.to_path_buf();
        let index = match cwd_index.get(&cwd).copied() {
            Some(index) => index,
            None => {
                let index = roles_by_cwd.len();
                cwd_index.insert(cwd.clone(), index);
                roles_by_cwd.push((cwd, Vec::new()));
                index
            }
        };
        roles_by_cwd[index]
            .1
            .push((thread.id.clone(), role.to_string()));
    }

    // One config load per distinct cwd, bounded and in input order.
    let loaded_by_cwd = collect_bounded_ordered(
        roles_by_cwd,
        RESTART_RECOVERY_AGENT_ROLE_CONFIG_CONCURRENCY,
        |(cwd, roled_threads)| async move {
            let role_names =
                config_manager
                    .load_latest_config(Some(cwd))
                    .await
                    .ok()
                    .map(|config| {
                        config
                            .agent_roles
                            .keys()
                            .cloned()
                            .chain(agent_roles::built_in_configs().keys().cloned())
                            .collect::<BTreeSet<_>>()
                    });
            (roled_threads, role_names)
        },
    )
    .await;

    let mut known = HashMap::new();
    for (roled_threads, role_names) in loaded_by_cwd {
        let Some(role_names) = role_names.as_ref() else {
            continue;
        };
        for (thread_id, role) in roled_threads {
            known.insert(thread_id, role_names.contains(&role));
        }
    }
    known
}

/// Evaluates one listed thread for restart recovery and returns its decision
/// label plus whether it issued the durable boundary scan.
///
/// This is the exact per-row logic that previously ran inline in a serial
/// `for` loop. It only touches the row's own status-transition lock plus
/// read-only runtime snapshots, so distinct rows are independent and may run
/// with bounded concurrency. Keeping it as a free function over the trait
/// objects (rather than a method on the processor) lets the equivalence tests
/// drive it with fakes.
async fn restart_recovery_row_verdict<'a>(
    thread: &Thread,
    // `None` means "do not gate on the role": either the thread has no stored
    // role, or the role set for its cwd could not be loaded. `Some(false)`
    // means the stored role is present but absent from the current config's
    // `agent_roles`, so `turn/start` would deterministically fail with
    // `unknown agent_type`.
    agent_role_known: Option<bool>,
    thread_watch_manager: &ThreadWatchManager,
    live_thread_inspection: &dyn LiveThreadInspectionRuntime,
    scan_durable_boundary: impl Fn(
        ThreadId,
    ) -> thread_store::ThreadStoreFuture<
        'a,
        thread_store::InterruptedTurnProbe,
    >,
    thread_state_manager: &ThreadStateManager,
    read_goal_status: impl Fn(
        ThreadId,
    ) -> state_api::StateApiFuture<'a, Option<state::ThreadGoalStatus>>,
) -> RestartRecoveryVerdict {
    use app_server_protocol::ThreadLifecycleFinalStatus;
    let verdict = |decision, scanned, cache_hit| RestartRecoveryVerdict {
        decision,
        scanned,
        cache_hit,
    };
    if thread.ephemeral {
        return verdict("ephemeral", false, false);
    }
    let Ok(thread_id) = ThreadId::from_string(&thread.id) else {
        return verdict("invalid_id", false, false);
    };
    // Lifecycle gate. The original set (Active / Waiting / an already-interrupted
    // final) is always admitted. A goal-gap thread — a turn that completed
    // normally while an active goal's continuation had not yet started — persists
    // `Final{Completed}` and would otherwise be rejected here; it is admitted as
    // a *candidate* only, then must still pass the active-goal, probe and
    // active-turn checks below before becoming eligible.
    let goal_gap_candidate = match &thread.lifecycle_status {
        ThreadLifecycleStatus::Active { .. }
        | ThreadLifecycleStatus::Waiting { .. }
        | ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        } => false,
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Completed { .. },
        } => true,
        _ => return verdict("lifecycle", false, false),
    };
    // `thread/read` already degrades an unresolvable stored agent role to a
    // persisted read-only view instead of auto-resuming. Restart recovery must
    // not offer such a thread as a candidate: `turn/start` would fail with
    // `unknown agent_type` on every startup and can never succeed until the
    // role definition itself is fixed.
    if agent_role_known == Some(false) {
        return verdict("unknown_agent_role", false, false);
    }
    // The transition guard serializes watch publication, lifecycle persistence
    // and watch removal for this row. Distinct rows take distinct locks, so
    // concurrent evaluation never holds two at once.
    let _transition = thread_watch_manager
        .lock_status_transition(thread.id.clone())
        .await;
    let admission_revision = live_thread_inspection.native_admission_revision();
    let native_veto = || match live_thread_inspection
        .has_live_turn_or_pending_input(thread_id)
        .now_or_never()
    {
        Some(false) => None,
        Some(true) => Some("active_turn"),
        None => Some("owner_busy"),
    };
    // Reject already admitted native work before reading the durable boundary,
    // and sample it again at publication.
    if let Some(decision) = native_veto() {
        return verdict(decision, false, false);
    }
    // A goal-gap thread has no interrupted turn, so it must own an active goal
    // to be worth recovering. This cheap status read runs before the expensive
    // durable scan so that ordinary completed threads (no goal / Paused /
    // BudgetLimited / Complete) are rejected without issuing a probe.
    if goal_gap_candidate {
        let active_goal = matches!(
            read_goal_status(thread_id).await,
            Ok(Some(state::ThreadGoalStatus::Active))
        );
        if !active_goal {
            return verdict("goal_inactive", false, false);
        }
    }
    // Bound disk lookup/scan time while holding the transition guard.
    let probe = match tokio::time::timeout(
        std::time::Duration::from_millis(250),
        scan_durable_boundary(thread_id),
    )
    .await
    {
        Ok(probe) => probe,
        Err(_) => return verdict("provenance_busy", true, false),
    };
    // A goal-gap thread has no interrupted turn in its rollout, so a clean
    // completed boundary is expected; only non-gap rows require the durable
    // boundary to prove an interruption.
    if !probe.interrupted && !goal_gap_candidate {
        return verdict("provenance", true, probe.cache_hit);
    }
    let cache_hit = probe.cache_hit;
    let status = thread_watch_manager
        .loaded_status_for_thread(&thread.id)
        .await;
    if !matches!(status, ThreadLifecycleStatus::NotLoaded) && status != thread.lifecycle_status {
        return verdict("watch_mismatch", true, cache_hit);
    }
    let active_turn = {
        let thread_state = thread_state_manager.thread_state(thread_id).await;
        let state = thread_state.lock().await;
        state.active_in_progress_turn_snapshot()
    };
    if active_turn.is_some_and(|turn| turn.started_at.is_some()) {
        return verdict("active_turn", true, cache_hit);
    }
    // Sample native work at the end, without waiting on owner locks. A
    // subsequent admission is outside this snapshot.
    if let Some(decision) = native_veto() {
        return verdict(decision, true, cache_hit);
    }
    if admission_revision != live_thread_inspection.native_admission_revision() {
        return verdict("admission_changed", true, cache_hit);
    }
    verdict("eligible", true, cache_hit)
}

/// Folds per-row verdicts (already in `data` order) into the response's
/// `restart_recovery_thread_ids` and scanned-thread count, and emits the
/// `self_marker` diagnostic. Keeping this separate from the fan-out lets the
/// equivalence tests assert the ordering, count and marker semantics against
/// the exact production code.
///
/// Returns `(eligible ids, scanned count, cache-hit count)`. The scanned count
/// keeps its original meaning (rows that issued the durable boundary probe);
/// cache hits are a subset of those whose probe was answered from the
/// process-local cache instead of a fresh tail read.
fn apply_restart_recovery_verdicts(
    data: &[Thread],
    verdicts: &[RestartRecoveryVerdict],
    self_marker_ids: &HashSet<String>,
) -> (Vec<String>, usize, usize) {
    debug_assert_eq!(
        data.len(),
        verdicts.len(),
        "every listed thread must have exactly one verdict"
    );
    let mut ids = Vec::new();
    let mut scanned_threads = 0usize;
    let mut cache_hits = 0usize;
    for (thread, verdict) in data.iter().zip(verdicts) {
        if verdict.scanned {
            scanned_threads += 1;
        }
        if verdict.cache_hit {
            cache_hits += 1;
        }
        if verdict.decision == "eligible" {
            ids.push(thread.id.clone());
        }
        if verdict.decision == "unknown_agent_role" {
            // Distinguish this from the ordinary lifecycle/provenance skips: the
            // thread is durable and would otherwise be recovered, but its
            // stored role no longer resolves, so every `turn/start` would fail
            // with `unknown agent_type`. Emitting the role makes the fix
            // (repair or remove the role definition) actionable from logs.
            tracing::warn!(
                target: "app_server.restart_recovery",
                thread_id = %thread.id,
                agent_role = thread.agent_role.as_deref().unwrap_or_default(),
                decision = verdict.decision,
                "skipping restart recovery candidate with unresolvable stored agent role"
            );
        }
        if self_marker_ids.len() == 1 && self_marker_ids.contains(&thread.id) {
            tracing::info!(target: "app_server.restart_recovery", marker_count = self_marker_ids.len(), decision = verdict.decision, "self_marker");
        }
    }
    if self_marker_ids.len() > 1 {
        tracing::warn!(target: "app_server.restart_recovery", marker_count = self_marker_ids.len(), decision = "ambiguous", "self_marker");
    }
    (ids, scanned_threads, cache_hits)
}

/// Resolves the `/self` system-root rows for restart-recovery diagnostics.
///
/// The durable `system_thread` marker written at `thread/start` is the
/// authority; the legacy `/self` display name remains a fallback for rows
/// created before the marker existed.
fn self_marker_thread_ids(threads: &[StoredThread]) -> HashSet<String> {
    threads
        .iter()
        .filter(|thread| {
            thread.system_thread.is_some() || thread.name.as_deref() == Some("/self")
        })
        .map(|thread| thread.thread_id.to_string())
        .collect()
}

fn trim_owned_nonempty(mut value: String) -> Option<String> {
    let start = value.len() - value.trim_start().len();
    let end = value.trim_end().len();
    if start >= end {
        return None;
    }
    value.truncate(end);
    value.drain(..start);
    Some(value)
}

fn select_live_metadata_thread_ids(
    rows: impl IntoIterator<Item = (ThreadId, bool)>,
) -> Vec<ThreadId> {
    rows.into_iter()
        .filter_map(|(thread_id, has_live_metadata_evidence)| {
            has_live_metadata_evidence.then_some(thread_id)
        })
        .collect()
}

fn select_live_metadata_cwds<'a>(
    rows: impl IntoIterator<Item = (&'a AbsolutePathBuf, bool)>,
) -> Vec<AbsolutePathBuf> {
    let mut seen = HashSet::new();
    rows.into_iter()
        .filter_map(|(cwd, has_live_metadata_evidence)| {
            (has_live_metadata_evidence && seen.insert(cwd)).then(|| cwd.clone())
        })
        .collect()
}

fn live_git_info_for_thread(
    cwd: &AbsolutePathBuf,
    has_live_metadata_evidence: bool,
    live_git_info_by_cwd: &HashMap<AbsolutePathBuf, Option<ApiGitInfo>>,
) -> Option<ApiGitInfo> {
    has_live_metadata_evidence
        .then(|| live_git_info_by_cwd.get(cwd).cloned().flatten())
        .flatten()
}

fn live_thread_lifecycle_overlay_from_facts(
    stored_status: ThreadLifecycleStatus,
    watch_status: ThreadLifecycleStatus,
    live_agent_status: Option<&AgentStatus>,
    runtime_status: Option<thread_service_api::ThreadRuntimeStatus>,
    has_active_turn: bool,
) -> LiveThreadLifecycleOverlay {
    match runtime_status {
        Some(thread_service_api::ThreadRuntimeStatus::Active)
            if matches!(live_agent_status, Some(AgentStatus::PendingInit)) =>
        {
            LiveThreadLifecycleOverlay::new(ThreadLifecycleStatus::Initializing, false, true)
        }
        Some(thread_service_api::ThreadRuntimeStatus::Active) => LiveThreadLifecycleOverlay::new(
            active_lifecycle_status_from_watch(&watch_status),
            true,
            true,
        ),
        Some(thread_service_api::ThreadRuntimeStatus::IdleWaitCommand) => {
            LiveThreadLifecycleOverlay::new(
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
                false,
                true,
            )
        }
        Some(thread_service_api::ThreadRuntimeStatus::IdleWaitChild) => {
            LiveThreadLifecycleOverlay::new(
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Child,
                },
                false,
                true,
            )
        }
        Some(thread_service_api::ThreadRuntimeStatus::IdleWaitEventSubscription) => {
            let outcome = prefer_durable_outcome_status(stored_status, watch_status);
            if !has_active_turn
                && matches!(
                    outcome,
                    ThreadLifecycleStatus::Final {
                        result: app_server_protocol::ThreadLifecycleFinalStatus::Interrupted,
                    }
                )
                && !matches!(live_agent_status, Some(AgentStatus::Errored(_)))
            {
                return LiveThreadLifecycleOverlay::new(outcome, false, true);
            }
            LiveThreadLifecycleOverlay::new(
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                },
                false,
                true,
            )
        }
        Some(thread_service_api::ThreadRuntimeStatus::Complete) => LiveThreadLifecycleOverlay::new(
            settled_loaded_lifecycle_status(
                prefer_durable_outcome_status(stored_status, watch_status),
                live_agent_status,
                false,
            ),
            false,
            false,
        ),
        None if has_active_turn => LiveThreadLifecycleOverlay::new(
            active_lifecycle_status_from_watch(&watch_status),
            true,
            true,
        ),
        None if matches!(
            watch_status,
            ThreadLifecycleStatus::Initializing
                | ThreadLifecycleStatus::Active { .. }
                | ThreadLifecycleStatus::Waiting { .. }
        ) =>
        {
            LiveThreadLifecycleOverlay::new(watch_status, false, true)
        }
        None => LiveThreadLifecycleOverlay::new(
            settled_loaded_lifecycle_status(
                prefer_durable_outcome_status(stored_status, watch_status),
                live_agent_status,
                true,
            ),
            false,
            false,
        ),
    }
}

fn active_lifecycle_status_from_watch(
    watch_status: &ThreadLifecycleStatus,
) -> ThreadLifecycleStatus {
    match watch_status {
        ThreadLifecycleStatus::Active { active_flags } if !active_flags.is_empty() => {
            ThreadLifecycleStatus::Active {
                active_flags: active_flags.clone(),
            }
        }
        _ => ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        },
    }
}

fn prefer_durable_outcome_status(
    stored_status: ThreadLifecycleStatus,
    watch_status: ThreadLifecycleStatus,
) -> ThreadLifecycleStatus {
    match watch_status {
        status @ (ThreadLifecycleStatus::Final { .. }
        | ThreadLifecycleStatus::SystemError { .. }) => status,
        _ => match stored_status {
            status @ (ThreadLifecycleStatus::Final { .. }
            | ThreadLifecycleStatus::SystemError { .. }) => status,
            _ => ThreadLifecycleStatus::NotLoaded,
        },
    }
}

fn settled_loaded_lifecycle_status(
    stored_status: ThreadLifecycleStatus,
    live_agent_status: Option<&AgentStatus>,
    allow_initializing: bool,
) -> ThreadLifecycleStatus {
    if allow_initializing && matches!(live_agent_status, Some(AgentStatus::PendingInit)) {
        return ThreadLifecycleStatus::Initializing;
    }
    if let Some(status) = live_agent_status.filter(|status| is_terminal_agent_status(status)) {
        return super::ops::thread_lifecycle_status_from_agent_status(status);
    }
    match stored_status {
        status @ (ThreadLifecycleStatus::Final { .. }
        | ThreadLifecycleStatus::SystemError { .. }) => status,
        _ => ThreadLifecycleStatus::completed(None),
    }
}

fn live_overlay_updated_at(stored_updated_at: i64) -> i64 {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    now.max(stored_updated_at.saturating_add(1))
}

/// Final product-surface fold for a `thread/list` row.
///
/// `thread/list` must never expose backend-only load states:
/// - `NotLoaded` reaching here means a cold row with no live work, so it settles
///   as a completed thread.
/// - `Initializing` reaching here survived the cold projection, so it reflects a
///   live runtime that is still starting up; it is shown as Active/Running (the
///   same state the UI renders for "initializing").
///
/// Every durable `Active`/`Waiting`/`Final`/`SystemError` fact is preserved.
fn settle_list_lifecycle_status(status: ThreadLifecycleStatus) -> ThreadLifecycleStatus {
    match status {
        ThreadLifecycleStatus::NotLoaded => ThreadLifecycleStatus::completed(None),
        ThreadLifecycleStatus::Initializing => ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        },
        status => status,
    }
}

async fn live_thread_git_info(cwd: &AbsolutePathBuf) -> Option<ApiGitInfo> {
    if get_git_repo_root(cwd.as_path()).is_none() {
        return None;
    }
    let git_info = collect_git_info(cwd.as_path()).await?;
    Some(ApiGitInfo {
        sha: git_info.commit_hash.map(|sha| sha.0),
        branch: git_info.branch,
        origin_url: git_info.repository_url,
    })
}

fn is_terminal_agent_status(status: &AgentStatus) -> bool {
    matches!(
        status,
        AgentStatus::Completed(_)
            | AgentStatus::Errored(_)
            | AgentStatus::Interrupted
            | AgentStatus::Shutdown
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use app_server_protocol::ThreadSourceKind;
    use chrono::DateTime;
    use chrono::Utc;
    use protocol::protocol::AskForApproval;
    use protocol::protocol::SandboxPolicy;
    use protocol::protocol::SessionSource;
    use protocol::protocol::SubAgentSource;
    use std::sync::Arc;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;
    use thread_service_api::ThreadRuntimeStatus;
    use tokio::sync::Barrier;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::PathExt;
    use utils_absolute_path::test_support::test_path_buf;

    fn turn_context(
        turn_id: &str,
        context_id: &str,
        kind: protocol::items::InjectedContextKind,
    ) -> RolloutItem {
        RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
            turn_id: Some(turn_id.to_string()),
            trace_id: None,
            cwd: PathBuf::from("/tmp"),
            current_date: None,
            timezone: None,
            approval_policy: AskForApproval::Never,
            sandbox_policy: SandboxPolicy::DangerFullAccess,
            permission_profile: None,
            network: None,
            file_system_sandbox_policy: None,
            model: "test-model".to_string(),
            personality: None,
            collaboration_mode: None,
            effort: None,
            summary: protocol::config_types::ReasoningSummary::Auto,
            user_instructions: None,
            developer_instructions: None,
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: Vec::new(),
                contextual_user_sections: Vec::new(),
                prepared_display_item: Some(protocol::items::InjectedContextItem {
                    id: context_id.to_string(),
                    kind: Some(kind),
                    injection_reason: None,
                    title: "Init Context".to_string(),
                    preview: String::new(),
                    sections: Vec::new(),
                }),
                assembly: Some(protocol::protocol::InjectedContextEnvelope {
                    id: context_id.to_string(),
                    injection_reason: None,
                    sections: Vec::new(),
                }),
            }),
            final_output_json_schema: None,
            truncation_policy: None,
        })
    }

    #[test]
    fn restart_recovery_timings_default_to_unset() {
        // A fresh timings struct has no restart-recovery duration and a zero
        // scanned-thread count. (The handler always writes the count; the
        // duration is only recorded when the phase gate is on.)
        let timings = ThreadListTimings::default();
        assert!(timings.restart_recovery.is_none());
        assert_eq!(timings.restart_recovery_scanned_threads, 0);
    }

    /// One row of the restart-recovery equivalence fixtures: the persisted
    /// thread plus how the fake runtime/store should answer for its id.
    struct RestartRecoveryCase {
        thread: Thread,
        /// Mirrors the production role gate: `None` = no stored role / unknown
        /// config, `Some(true)` = role resolves, `Some(false)` = stored role
        /// does not resolve in the current config.
        agent_role_known: Option<bool>,
        live_veto: LiveVeto,
        store_scan: StoreScan,
        goal_status: Option<state::ThreadGoalStatus>,
    }

    #[derive(Clone, Copy)]
    enum LiveVeto {
        NoLiveWork,
        LiveWork,
    }

    #[derive(Clone, Copy)]
    enum StoreScan {
        Interrupted,
        NotInterrupted,
        Hang,
    }

    fn recovery_thread(
        id: ThreadId,
        lifecycle_status: ThreadLifecycleStatus,
        ephemeral: bool,
    ) -> Thread {
        Thread {
            id: id.to_string(),
            session_id: id.to_string(),
            forked_from_id: None,
            preview: "preview".to_string(),
            ephemeral,
            model_provider: "test-provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status,
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli.into(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: None,
            pending_input: None,
        }
    }

    /// Minimal live-inspection double: `native_admission_revision` is constant
    /// so the second sample never differs, and `has_live_turn_or_pending_input`
    /// resolves immediately (non-blocking, so `now_or_never` observes it) to a
    /// fixed answer per thread.
    struct FakeLiveInspection {
        live_threads: HashSet<ThreadId>,
    }

    impl FakeLiveInspection {
        fn new(cases: &[RestartRecoveryCase]) -> Self {
            let live_threads = cases
                .iter()
                .filter(|case| matches!(case.live_veto, LiveVeto::LiveWork))
                .filter_map(|case| ThreadId::from_string(&case.thread.id).ok())
                .collect();
            Self { live_threads }
        }
    }

    impl thread_service_api::LiveThreadInspectionRuntime for FakeLiveInspection {
        fn has_live_turn_or_pending_input(
            &self,
            thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool> {
            let has_live = self.live_threads.contains(&thread_id);
            Box::pin(async move { has_live })
        }

        fn list_live_thread_ids(
            &self,
        ) -> thread_service_api::ThreadServiceFuture<'_, Vec<ThreadId>> {
            unimplemented!("restart recovery does not list live ids")
        }

        fn is_live_thread_loaded(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool> {
            unimplemented!("restart recovery does not inspect loaded state")
        }

        fn live_thread_info(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadInfo>,
        > {
            unimplemented!("restart recovery does not read live info")
        }

        fn live_thread_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadSnapshot>,
        > {
            unimplemented!("restart recovery does not read live snapshots")
        }

        fn live_thread_config_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::ThreadConfigSnapshot>,
        > {
            unimplemented!("restart recovery does not read config snapshots")
        }

        fn live_thread_config_refresh_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadConfigRefreshSnapshot>,
        > {
            unimplemented!("restart recovery does not read refresh snapshots")
        }

        fn live_thread_feature_enabled(
            &self,
            _thread_id: ThreadId,
            _feature: features::Feature,
        ) -> thread_service_api::ThreadServiceFuture<'_, protocol::error::ProtocolResult<bool>>
        {
            unimplemented!("restart recovery does not read feature flags")
        }
    }

    /// Runs the row evaluator over `cases` with bounded concurrency, folds the
    /// verdicts through the production helper, and returns
    /// `(per-row (decision, scanned), eligible ids, scanned count)` — exactly
    /// what the handler consumes and reports.
    async fn evaluate_cases(
        cases: &[RestartRecoveryCase],
    ) -> (Vec<(String, bool)>, Vec<String>, usize) {
        let watch_manager = ThreadWatchManager::new();
        let thread_state_manager = ThreadStateManager::new();
        let inspection = FakeLiveInspection::new(cases);
        let scans: HashMap<ThreadId, StoreScan> = cases
            .iter()
            .filter_map(|case| {
                Some((
                    ThreadId::from_string(&case.thread.id).ok()?,
                    case.store_scan,
                ))
            })
            .collect();
        let goals: HashMap<ThreadId, Option<state::ThreadGoalStatus>> = cases
            .iter()
            .filter_map(|case| {
                Some((
                    ThreadId::from_string(&case.thread.id).ok()?,
                    case.goal_status,
                ))
            })
            .collect();
        let agent_role_known: HashMap<String, bool> = cases
            .iter()
            .filter_map(|case| Some((case.thread.id.clone(), case.agent_role_known?)))
            .collect();
        let threads: Vec<Thread> = cases.iter().map(|case| case.thread.clone()).collect();
        let verdicts = collect_bounded_ordered(
            threads.clone(),
            RESTART_RECOVERY_SCAN_CONCURRENCY,
            |thread| {
                let watch_manager = &watch_manager;
                let inspection = &inspection;
                let scans = &scans;
                let goals = &goals;
                let agent_role_known = &agent_role_known;
                let thread_state_manager = &thread_state_manager;
                async move {
                    restart_recovery_row_verdict(
                        &thread,
                        agent_role_known.get(&thread.id).copied(),
                        watch_manager,
                        inspection,
                        |thread_id| {
                            let scan = scans
                                .get(&thread_id)
                                .copied()
                                .unwrap_or(StoreScan::NotInterrupted);
                            Box::pin(async move {
                                let interrupted = match scan {
                                    StoreScan::Interrupted => true,
                                    StoreScan::NotInterrupted => false,
                                    StoreScan::Hang => {
                                        tokio::time::sleep(std::time::Duration::from_secs(60))
                                            .await;
                                        true
                                    }
                                };
                                thread_store::InterruptedTurnProbe {
                                    interrupted,
                                    cache_hit: false,
                                }
                            })
                        },
                        thread_state_manager,
                        |thread_id| {
                            let goal_status = goals.get(&thread_id).copied().flatten();
                            Box::pin(async move { Ok(goal_status) })
                        },
                    )
                    .await
                }
            },
        )
        .await;
        let per_row: Vec<(String, bool)> = verdicts
            .iter()
            .map(|verdict| (verdict.decision.to_string(), verdict.scanned))
            .collect();
        let self_marker_ids: HashSet<String> = threads
            .iter()
            .filter(|thread| thread.name.as_deref() == Some("/self"))
            .map(|thread| thread.id.clone())
            .collect();
        let (ids, scanned, _cache_hits) =
            apply_restart_recovery_verdicts(&threads, &verdicts, &self_marker_ids);
        (per_row, ids, scanned)
    }

    fn interrupted() -> ThreadLifecycleStatus {
        ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        }
    }

    /// Mixed-state rows must produce exactly the serial decisions, in `data`
    /// order (not completion order). Ordering is forced by making earlier rows
    /// finish slower than later ones; a completion-ordered implementation would
    /// reorder the eligible ids.
    #[tokio::test]
    async fn mixed_states_keep_serial_decision_order() {
        let cases = vec![
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), true),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::LiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::NotInterrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(
                    ThreadId::new(),
                    ThreadLifecycleStatus::completed(None),
                    false,
                ),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
        ];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![
                ("eligible".to_string(), true),
                ("ephemeral".to_string(), false),
                ("active_turn".to_string(), false),
                ("provenance".to_string(), true),
                ("goal_inactive".to_string(), false),
            ],
            "decisions must follow data order regardless of completion order"
        );
        assert_eq!(
            ids,
            vec![cases[0].thread.id.clone()],
            "only the eligible row is collected, in data order"
        );
        assert_eq!(scanned, 2, "eligible + provenance rows issue the scan");
    }

    /// Confirms the persisted lifecycle of a goal-gap thread: a turn that
    /// completed normally while an active goal's continuation has not yet
    /// started. On `TurnComplete` the runtime reports `Active` (the goal
    /// continuation reserves the next idle turn), but `post_turn_runtime_status_flags`
    /// deliberately discards that stale in-turn snapshot, so the thread's
    /// projected lifecycle is `Final{Completed}` — not `Active`. This is the
    /// state the widened restart-recovery gate must admit.
    #[tokio::test]
    async fn goal_gap_thread_persists_final_completed_lifecycle() {
        let watch_manager = ThreadWatchManager::new();
        let thread = recovery_thread(ThreadId::new(), ThreadLifecycleStatus::NotLoaded, false);
        let thread_id = thread.id.clone();
        watch_manager.upsert_thread(thread).await;

        watch_manager.note_turn_started(&thread_id).await;
        assert!(matches!(
            watch_manager.loaded_status_for_thread(&thread_id).await,
            ThreadLifecycleStatus::Active { .. }
        ));

        // The goal continuation reports `Active` after the turn completes, but
        // `post_turn_runtime_status_flags(Active)` is `(false, false, false)`
        // (proven by `post_turn_runtime_status_flags_discard_stale_active_after_turn_complete`
        // in `bespoke_event_handling::tests`), so the post-turn snapshot
        // discards the stale in-turn `Active`.
        watch_manager
            .note_turn_completed(
                &thread_id,
                Some("done".to_string()),
                None,
                /*wait_child*/ false,
                /*wait_command*/ false,
                /*wait_event_subscription*/ false,
            )
            .await;

        assert_eq!(
            watch_manager.loaded_status_for_thread(&thread_id).await,
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Completed {
                    last_agent_message: Some("done".to_string()),
                },
            },
            "goal-gap thread must persist Final{{Completed}}, not Active",
        );
    }

    /// A lifecycle-admitted thread whose stored `agent_role` no longer resolves
    /// in the current config must be excluded as `unknown_agent_role` before the
    /// durable-boundary work, because `turn/start` would deterministically fail
    /// with `unknown agent_type` on every startup. This mirrors the
    /// `thread/read` fallback to a persisted read-only view.
    #[tokio::test]
    async fn unknown_agent_role_is_not_a_recovery_candidate() {
        let mut thread = recovery_thread(ThreadId::new(), interrupted(), false);
        thread.agent_role = Some("perf-owner".to_string());
        let cases = vec![RestartRecoveryCase {
            thread,
            agent_role_known: Some(false),
            live_veto: LiveVeto::NoLiveWork,
            store_scan: StoreScan::Interrupted,
            goal_status: None,
        }];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![("unknown_agent_role".to_string(), false)],
            "an unresolvable stored role must be labelled unknown_agent_role"
        );
        assert!(
            ids.is_empty(),
            "an unknown-agent-role thread must not be offered as a recovery candidate"
        );
        assert_eq!(scanned, 0, "the role gate rejects before the durable probe");
    }

    /// A stored `agent_role` that still resolves in the current config keeps
    /// the original lifecycle/provenance verdicts: the role gate must not
    /// perturb legitimate recovery.
    #[tokio::test]
    async fn known_agent_role_stays_eligible() {
        let mut thread = recovery_thread(ThreadId::new(), interrupted(), false);
        thread.agent_role = Some("perf-owner".to_string());
        let cases = vec![RestartRecoveryCase {
            thread,
            agent_role_known: Some(true),
            live_veto: LiveVeto::NoLiveWork,
            store_scan: StoreScan::Interrupted,
            goal_status: None,
        }];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![("eligible".to_string(), true)],
            "a resolvable stored role must not be filtered"
        );
        assert_eq!(ids, vec![cases[0].thread.id.clone()]);
        assert_eq!(scanned, 1);
    }

    /// Built-in roles are not part of `Config::agent_roles` (only user-defined
    /// roles are loaded there), but `resolve_role_config` falls back to
    /// `built_in_configs()`. A stored built-in role such as `default` must
    /// therefore count as resolvable; otherwise the role gate would silently
    /// drop legitimate recovery of default-role threads.
    #[test]
    fn built_in_roles_resolve_against_built_in_configs() {
        let mut roles: BTreeSet<String> = BTreeSet::new();
        roles.extend(agent_roles::built_in_configs().keys().cloned());
        assert!(
            roles.contains(agent_roles::DEFAULT_ROLE_NAME),
            "the default role must resolve through built_in_configs()"
        );
        assert!(
            agent_roles::resolve_role_config(&Default::default(), agent_roles::DEFAULT_ROLE_NAME)
                .is_some(),
            "resolve_role_config must agree that `default` is a known role"
        );
    }

    /// A thread with no stored role is unaffected: the lifecycle gate still
    /// decides, and a role-gate result of `None` is not a rejection.
    #[tokio::test]
    async fn missing_agent_role_keeps_lifecycle_verdict() {
        let cases = vec![
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), ThreadLifecycleStatus::NotLoaded, false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::NotInterrupted,
                goal_status: None,
            },
        ];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![
                ("eligible".to_string(), true),
                ("lifecycle".to_string(), false),
            ],
            "no stored role must fall through to the original lifecycle gate"
        );
        assert_eq!(ids, vec![cases[0].thread.id.clone()]);
        assert_eq!(scanned, 1);
    }

    /// (a) A goal-gap thread — `Final{Completed}` with an Active goal and no
    /// active turn — is admitted by the widened lifecycle gate and becomes
    /// eligible, so restart recovery resumes it.
    #[tokio::test]
    async fn goal_gap_completed_with_active_goal_is_eligible() {
        let cases = vec![RestartRecoveryCase {
            thread: recovery_thread(
                ThreadId::new(),
                ThreadLifecycleStatus::completed(None),
                false,
            ),
            agent_role_known: None,
            live_veto: LiveVeto::NoLiveWork,
            store_scan: StoreScan::NotInterrupted,
            goal_status: Some(state::ThreadGoalStatus::Active),
        }];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![("eligible".to_string(), true)],
            "a completed goal-gap thread with an active goal must be eligible"
        );
        assert_eq!(ids, vec![cases[0].thread.id.clone()]);
        assert_eq!(scanned, 1, "the goal-gap candidate issues the probe");
    }

    /// (b)+(c) A `Final{Completed}` thread without an Active goal — no goal at
    /// all, or a Paused goal (e.g. user stopped it) — must stay ineligible, so
    /// the widened gate never auto-resumes finished/stopped threads.
    #[tokio::test]
    async fn completed_without_active_goal_is_not_eligible() {
        let cases = vec![
            RestartRecoveryCase {
                thread: recovery_thread(
                    ThreadId::new(),
                    ThreadLifecycleStatus::completed(None),
                    false,
                ),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::NotInterrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(
                    ThreadId::new(),
                    ThreadLifecycleStatus::completed(None),
                    false,
                ),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::NotInterrupted,
                goal_status: Some(state::ThreadGoalStatus::Paused),
            },
        ];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![
                ("goal_inactive".to_string(), false),
                ("goal_inactive".to_string(), false),
            ],
            "completed threads without an active goal must not be eligible"
        );
        assert!(
            ids.is_empty(),
            "no completed-without-active-goal row resumes"
        );
        assert_eq!(scanned, 0, "inactive goals are rejected before the probe");
    }

    /// A goal-gap candidate (Final{Completed} + Active goal) whose runtime still
    /// reports live work is rejected as `active_turn` by the pre-probe
    /// `native_veto`, and no durable probe is issued (`scanned == 0`). This
    /// locks in that the widened lifecycle gate does not let a still-live gap
    /// candidate through, and that it is vetoed before the expensive scan.
    #[tokio::test]
    async fn goal_gap_with_active_turn_is_not_eligible() {
        let cases = vec![RestartRecoveryCase {
            thread: recovery_thread(
                ThreadId::new(),
                ThreadLifecycleStatus::completed(None),
                false,
            ),
            agent_role_known: None,
            live_veto: LiveVeto::LiveWork,
            store_scan: StoreScan::NotInterrupted,
            goal_status: Some(state::ThreadGoalStatus::Active),
        }];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![("active_turn".to_string(), false)],
            "a goal-gap candidate with an active turn must not be eligible"
        );
        assert!(ids.is_empty(), "active-turn gap candidate must not resume");
        assert_eq!(scanned, 0, "native veto rejects before the probe");
    }

    /// A row whose durable scan exceeds 250ms is judged `provenance_busy`
    /// without affecting the rows evaluated alongside it.
    #[tokio::test]
    async fn slow_scan_is_provenance_busy_and_does_not_block_others() {
        let slow = recovery_thread(ThreadId::new(), interrupted(), false);
        let fast = recovery_thread(ThreadId::new(), interrupted(), false);
        let cases = vec![
            RestartRecoveryCase {
                thread: slow.clone(),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Hang,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: fast.clone(),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
        ];

        let (verdicts, ids, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            verdicts,
            vec![
                ("provenance_busy".to_string(), true),
                ("eligible".to_string(), true),
            ],
            "a timed-out scan is provenance_busy and must not block the other row"
        );
        assert_eq!(ids, vec![fast.id.clone()]);
        assert_eq!(scanned, 2, "both rows issue the scan (one times out)");
    }

    /// `scanned` tracks whether the durable scan was actually issued: a
    /// vetoed row is not scanned, a scanned row (even on timeout) is.
    #[tokio::test]
    async fn scanned_flag_counts_only_rows_that_issue_the_scan() {
        let cases = vec![
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), true),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::LiveWork,
                store_scan: StoreScan::Interrupted,
                goal_status: None,
            },
            RestartRecoveryCase {
                thread: recovery_thread(ThreadId::new(), interrupted(), false),
                agent_role_known: None,
                live_veto: LiveVeto::NoLiveWork,
                store_scan: StoreScan::Hang,
                goal_status: None,
            },
        ];

        let (verdicts, _, scanned) = evaluate_cases(&cases).await;
        assert_eq!(
            scanned, 2,
            "only the eligible row and the timed-out row issue the scan"
        );
        assert_eq!(verdicts[3].0, "provenance_busy");
    }

    /// `marker_count > 1` must emit exactly one `ambiguous` warn and no
    /// per-marker warns, even though the rows are evaluated concurrently.
    #[tokio::test]
    async fn multiple_self_markers_emit_one_ambiguous_warn() {
        use std::sync::Mutex as StdMutex;
        use tracing::field::Field;
        use tracing::field::Visit;
        use tracing_subscriber::layer::SubscriberExt;

        #[derive(Clone, Default)]
        struct Captured {
            decisions: Arc<StdMutex<Vec<(String, tracing::Level)>>>,
        }
        #[derive(Default)]
        struct Fields(Vec<(String, String)>);
        impl Visit for Fields {
            fn record_str(&mut self, field: &Field, value: &str) {
                self.0.push((field.name().to_string(), value.to_string()));
            }
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                self.0
                    .push((field.name().to_string(), format!("{value:?}")));
            }
        }
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Captured {
            fn on_event(
                &self,
                event: &tracing::Event<'_>,
                _ctx: tracing_subscriber::layer::Context<'_, S>,
            ) {
                if event.metadata().target() != "app_server.restart_recovery" {
                    return;
                }
                let mut fields = Fields::default();
                event.record(&mut fields);
                let decision = fields
                    .0
                    .iter()
                    .find(|(name, _)| name == "decision")
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                self.decisions
                    .lock()
                    .unwrap()
                    .push((decision, *event.metadata().level()));
            }
        }

        let mut first = recovery_thread(ThreadId::new(), interrupted(), false);
        first.name = Some("/self".to_string());
        let mut second = recovery_thread(ThreadId::new(), interrupted(), false);
        second.name = Some("/self".to_string());
        let data = vec![first, second];
        let verdicts = vec![
            RestartRecoveryVerdict {
                decision: "eligible",
                scanned: true,
                cache_hit: false,
            },
            RestartRecoveryVerdict {
                decision: "provenance",
                scanned: true,
                cache_hit: false,
            },
        ];

        let captured = Captured::default();
        let subscriber = tracing_subscriber::registry().with(captured.clone());
        let (ids, scanned, cache_hits) = tracing::subscriber::with_default(subscriber, || {
            apply_restart_recovery_verdicts(&data, &verdicts, &data.iter().map(|thread| thread.id.clone()).collect())
        });

        assert_eq!(ids, vec![data[0].id.clone()]);
        assert_eq!(scanned, 2);
        assert_eq!(cache_hits, 0);
        let decisions = captured.decisions.lock().unwrap().clone();
        assert_eq!(
            decisions,
            vec![("ambiguous".to_string(), tracing::Level::WARN)],
            "marker_count > 1 must emit exactly one ambiguous WARN"
        );
    }

    /// A single `/self` marker on the normal path is a routine recovery
    /// decision, not an error: it must be INFO. The `ambiguous` anomaly (more
    /// than one marker) stays WARN.
    #[tokio::test]
    async fn single_self_marker_eligible_emits_info() {
        use std::sync::Mutex as StdMutex;
        use tracing::field::Field;
        use tracing::field::Visit;
        use tracing_subscriber::layer::SubscriberExt;

        #[derive(Clone, Default)]
        struct Captured {
            events: Arc<StdMutex<Vec<(String, tracing::Level)>>>,
        }
        #[derive(Default)]
        struct Fields(Vec<(String, String)>);
        impl Visit for Fields {
            fn record_str(&mut self, field: &Field, value: &str) {
                self.0.push((field.name().to_string(), value.to_string()));
            }
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                self.0
                    .push((field.name().to_string(), format!("{value:?}")));
            }
        }
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Captured {
            fn on_event(
                &self,
                event: &tracing::Event<'_>,
                _ctx: tracing_subscriber::layer::Context<'_, S>,
            ) {
                if event.metadata().target() != "app_server.restart_recovery" {
                    return;
                }
                let mut fields = Fields::default();
                event.record(&mut fields);
                let decision = fields
                    .0
                    .iter()
                    .find(|(name, _)| name == "decision")
                    .map(|(_, value)| value.clone())
                    .unwrap_or_default();
                self.events
                    .lock()
                    .unwrap()
                    .push((decision, *event.metadata().level()));
            }
        }

        let mut thread = recovery_thread(ThreadId::new(), interrupted(), false);
        thread.name = Some("/self".to_string());
        let data = vec![thread];
        let verdicts = vec![RestartRecoveryVerdict {
            decision: "eligible",
            scanned: true,
            cache_hit: false,
        }];

        let captured = Captured::default();
        let subscriber = tracing_subscriber::registry().with(captured.clone());
        let _ = tracing::subscriber::with_default(subscriber, || {
            apply_restart_recovery_verdicts(&data, &verdicts, &data.iter().map(|thread| thread.id.clone()).collect())
        });

        let events = captured.events.lock().unwrap().clone();
        assert_eq!(
            events,
            vec![("eligible".to_string(), tracing::Level::INFO)],
            "single-marker eligible self_marker must be exactly one INFO"
        );
    }

    /// `apply_restart_recovery_verdicts` must count cache hits independently of
    /// the scanned-thread count, so the install-time log can prove the cache
    /// engaged. `scanned` keeps its original meaning (rows that issued the
    /// probe); `cache_hits` is the subset served from the process cache.
    #[test]
    fn apply_verdicts_counts_cache_hits_separately_from_scanned() {
        let data = vec![
            recovery_thread(ThreadId::new(), interrupted(), false),
            recovery_thread(ThreadId::new(), interrupted(), false),
            recovery_thread(ThreadId::new(), interrupted(), false),
        ];
        let verdicts = vec![
            RestartRecoveryVerdict {
                decision: "eligible",
                scanned: true,
                cache_hit: false,
            },
            RestartRecoveryVerdict {
                decision: "eligible",
                scanned: true,
                cache_hit: true,
            },
            RestartRecoveryVerdict {
                decision: "lifecycle",
                scanned: false,
                cache_hit: false,
            },
        ];
        let (_ids, scanned, cache_hits) =
            apply_restart_recovery_verdicts(&data, &verdicts, &HashSet::new());
        assert_eq!(scanned, 2, "two rows issued the durable probe");
        assert_eq!(cache_hits, 1, "one of those probes was a cache hit");
    }

    /// A skipped unknown-role thread must be distinguishable from an ordinary
    /// lifecycle skip in the diagnostics: the log carries the thread id, the
    /// stored role, and the `unknown_agent_role` decision.
    #[test]
    fn unknown_agent_role_skip_emits_actionable_warn() {
        use std::sync::Mutex as StdMutex;
        use tracing::field::Field;
        use tracing::field::Visit;
        use tracing_subscriber::layer::SubscriberExt;

        #[derive(Clone, Default)]
        struct Captured {
            events: Arc<StdMutex<Vec<(tracing::Level, Vec<(String, String)>)>>>,
        }
        #[derive(Default)]
        struct Fields(Vec<(String, String)>);
        impl Visit for Fields {
            fn record_str(&mut self, field: &Field, value: &str) {
                self.0.push((field.name().to_string(), value.to_string()));
            }
            fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
                self.0
                    .push((field.name().to_string(), format!("{value:?}")));
            }
        }
        impl<S: tracing::Subscriber> tracing_subscriber::Layer<S> for Captured {
            fn on_event(
                &self,
                event: &tracing::Event<'_>,
                _ctx: tracing_subscriber::layer::Context<'_, S>,
            ) {
                if event.metadata().target() != "app_server.restart_recovery" {
                    return;
                }
                let mut fields = Fields::default();
                event.record(&mut fields);
                self.events
                    .lock()
                    .unwrap()
                    .push((*event.metadata().level(), fields.0));
            }
        }

        let mut thread = recovery_thread(ThreadId::new(), interrupted(), false);
        thread.agent_role = Some("perf-owner".to_string());
        let thread_id = thread.id.clone();
        let data = vec![thread];
        let verdicts = vec![RestartRecoveryVerdict {
            decision: "unknown_agent_role",
            scanned: false,
            cache_hit: false,
        }];

        let captured = Captured::default();
        let subscriber = tracing_subscriber::registry().with(captured.clone());
        let (ids, scanned, _) = tracing::subscriber::with_default(subscriber, || {
            apply_restart_recovery_verdicts(&data, &verdicts, &HashSet::new())
        });
        assert!(ids.is_empty());
        assert_eq!(scanned, 0);

        let events = captured.events.lock().unwrap().clone();
        assert_eq!(events.len(), 1, "exactly one diagnostic event");
        let (level, fields) = &events[0];
        assert_eq!(*level, tracing::Level::WARN);
        let field = |name: &str| {
            fields
                .iter()
                .find(|(field, _)| field == name)
                .map(|(_, value)| value.as_str())
        };
        assert_eq!(field("thread_id"), Some(thread_id.as_str()));
        assert_eq!(field("agent_role"), Some("perf-owner"));
        assert_eq!(field("decision"), Some("unknown_agent_role"));
    }

    /// Reverse guard for the fan-out: the bounded collection must both cap
    /// concurrency at the named constant and preserve input order. A regression
    /// to unbounded `join_all` (over-cap concurrency) or to completion-order
    /// collection (reordered results) fails this test.
    #[tokio::test]
    async fn bounded_scan_respects_constant_and_input_order() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let row_count = RESTART_RECOVERY_SCAN_CONCURRENCY * 2;
        let barrier = Arc::new(Barrier::new(RESTART_RECOVERY_SCAN_CONCURRENCY));

        let rows = collect_bounded_ordered(
            0..row_count,
            RESTART_RECOVERY_SCAN_CONCURRENCY,
            |row_index| {
                let active = Arc::clone(&active);
                let max_active = Arc::clone(&max_active);
                let barrier = Arc::clone(&barrier);
                async move {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(current, Ordering::SeqCst);
                    // Only the first full wave reaches the barrier; later rows
                    // pass once the first wave drains. Sleeping in reverse order
                    // makes completion order the opposite of input order.
                    // Bound the wait so a regression that lowers the effective
                    // concurrency (fewer than `limit` tasks ever overlap) fails
                    // the assertion below instead of hanging the test.
                    tokio::time::timeout(std::time::Duration::from_secs(5), barrier.wait())
                        .await
                        .expect("bounded collection must reach the configured concurrency");
                    tokio::time::sleep(std::time::Duration::from_millis(
                        (row_count - row_index) as u64,
                    ))
                    .await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    row_index
                }
            },
        )
        .await;

        assert_eq!(
            rows,
            (0..row_count).collect::<Vec<_>>(),
            "results must follow input order, not completion order"
        );
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            RESTART_RECOVERY_SCAN_CONCURRENCY,
            "concurrency must be capped exactly at the named constant"
        );
    }

    #[test]
    fn projection_revision_is_cached_only_when_items_match_it() {
        assert_eq!(
            display_revision_for_projection(/*items_match_revision*/ true, 42),
            Some(42),
            "an untouched snapshot keeps its revision and may be cached"
        );
        assert_eq!(
            display_revision_for_projection(/*items_match_revision*/ false, 42),
            None,
            "a snapshot rewritten by the legacy upgrade must not be cached"
        );
    }

    #[test]
    fn effective_init_context_keeps_first_turn_for_each_identity() {
        let mut effective = None;
        update_effective_init_context(&mut effective, "context-a", "turn-1");
        update_effective_init_context(&mut effective, "context-a", "turn-2");
        assert_eq!(
            effective,
            Some(EffectiveInitContext {
                id: "context-a".to_string(),
                effective_from_turn_id: "turn-1".to_string(),
            })
        );

        update_effective_init_context(&mut effective, "context-b", "turn-4");
        update_effective_init_context(&mut effective, "context-b", "turn-5");
        assert_eq!(
            effective,
            Some(EffectiveInitContext {
                id: "context-b".to_string(),
                effective_from_turn_id: "turn-4".to_string(),
            })
        );
    }

    #[test]
    fn effective_init_context_reduces_typed_rollout_items_with_rollback() {
        let ordinary_initialization = vec![turn_context(
            "turn-1",
            "context-a",
            protocol::items::InjectedContextKind::Initialization,
        )];
        assert_eq!(
            effective_init_context_from_display_items(&ordinary_initialization),
            Some(EffectiveInitContext {
                id: "context-a".to_string(),
                effective_from_turn_id: "turn-1".to_string(),
            })
        );

        let compacted_then_rolled_back = vec![
            turn_context(
                "turn-1",
                "context-a",
                protocol::items::InjectedContextKind::Initialization,
            ),
            turn_context(
                "turn-2",
                "context-b",
                protocol::items::InjectedContextKind::CompactionBoundary,
            ),
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
                protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
            )),
        ];
        assert_eq!(
            effective_init_context_from_display_items(&compacted_then_rolled_back),
            Some(EffectiveInitContext {
                id: "context-a".to_string(),
                effective_from_turn_id: "turn-1".to_string(),
            })
        );

        let compacted = &compacted_then_rolled_back[..2];
        assert_eq!(
            effective_init_context_from_display_items(compacted),
            Some(EffectiveInitContext {
                id: "context-b".to_string(),
                effective_from_turn_id: "turn-2".to_string(),
            })
        );

        let tools_item_does_not_replace_current = vec![
            turn_context(
                "turn-1",
                "context-a",
                protocol::items::InjectedContextKind::Initialization,
            ),
            turn_context(
                "turn-2",
                "context-a:tools",
                protocol::items::InjectedContextKind::InitializationTools,
            ),
        ];
        assert_eq!(
            effective_init_context_from_display_items(&tools_item_does_not_replace_current),
            Some(EffectiveInitContext {
                id: "context-a".to_string(),
                effective_from_turn_id: "turn-1".to_string(),
            })
        );

        let mut legacy = turn_context(
            "legacy-turn",
            "discarded-typed-id",
            protocol::items::InjectedContextKind::Initialization,
        );
        let RolloutItem::TurnContext(legacy_context) = &mut legacy else {
            unreachable!("turn_context helper always returns a TurnContext");
        };
        legacy_context.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
            developer_sections: vec!["exact legacy developer text".to_string()],
            contextual_user_sections: vec!["exact legacy user text".to_string()],
            ..Default::default()
        });
        let thread_id = ThreadId::new();
        let mut first_projection = vec![legacy.clone()];
        let first_facts =
            thread_service::legacy_init_context::project_legacy_init_context(&mut first_projection);
        let mut second_projection = vec![legacy];
        let second_facts = thread_service::legacy_init_context::project_legacy_init_context(
            &mut second_projection,
        );
        assert_eq!(first_facts, second_facts);
        let effective = effective_init_context_from_display_items(&first_projection)
            .expect("legacy projection should have a current identity");
        assert_eq!(effective.effective_from_turn_id, "legacy-turn");
        let mut projected_thread =
            build_thread_from_live_snapshot(thread_id, &live_snapshot_for_projection(thread_id));
        populate_thread_turns_for_persisted_read(&mut projected_thread, &first_projection);
        restore_legacy_init_context_display_fact(
            &mut projected_thread,
            &first_facts,
            Some(&effective.id),
            Some(&effective.effective_from_turn_id),
        );
        let displayed = projected_thread
            .turns
            .iter()
            .flat_map(|turn| turn.items.iter())
            .find_map(|item| match item {
                ThreadItem::InjectedContext { id, sections, .. } if id == &effective.id => {
                    Some(sections)
                }
                _ => None,
            });
        assert_eq!(
            displayed
                .expect("effective legacy item must be retrievable")
                .iter()
                .map(|section| section.text.as_str())
                .collect::<Vec<_>>(),
            ["exact legacy developer text", "exact legacy user text"]
        );

        let display_snapshot = thread_service_api::LiveThreadDisplaySnapshot {
            items: second_projection
                .into_iter()
                .map(std::sync::Arc::new)
                .collect(),
            ..Default::default()
        };
        let mut live_thread = project_thread_from_runtime_snapshots(
            thread_id,
            &live_snapshot_for_projection(thread_id),
            display_snapshot,
            /*include_turns*/ true,
        );
        restore_legacy_init_context_display_fact(
            &mut live_thread,
            &second_facts,
            Some(&effective.id),
            Some(&effective.effective_from_turn_id),
        );
        assert!(live_thread.turns.iter().any(|turn| {
            turn.id == "legacy-turn"
                && turn.completed_at.is_none()
                && turn.items.iter().any(
                    |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == &effective.id),
                )
        }));

        let legacy_context = |turn_id: &str, text: &str| {
            let mut item = turn_context(
                turn_id,
                "discarded-typed-id",
                protocol::items::InjectedContextKind::Initialization,
            );
            let RolloutItem::TurnContext(context) = &mut item else {
                unreachable!("turn_context helper always returns a TurnContext");
            };
            context.init_context_snapshot = Some(protocol::protocol::InitContextSnapshot {
                developer_sections: vec![text.to_string()],
                ..Default::default()
            });
            item
        };
        let mut switched_items = vec![
            legacy_context("turn-1", "context A"),
            legacy_context("turn-2", "context B"),
            legacy_context("turn-3", "context A"),
        ];
        let switched_facts =
            thread_service::legacy_init_context::project_legacy_init_context(&mut switched_items);
        let switched_effective = effective_init_context_from_display_items(&switched_items)
            .expect("switched legacy identity");
        assert_eq!(switched_effective.effective_from_turn_id, "turn-3");
        let mut switched_thread =
            build_thread_from_live_snapshot(thread_id, &live_snapshot_for_projection(thread_id));
        populate_thread_turns_for_persisted_read(&mut switched_thread, &switched_items);
        restore_legacy_init_context_display_fact(
            &mut switched_thread,
            &switched_facts,
            Some(&switched_effective.id),
            Some(&switched_effective.effective_from_turn_id),
        );
        assert!(switched_thread.turns.iter().any(|turn| {
            turn.id == "turn-3"
                && turn.items.iter().any(
                    |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == &switched_effective.id),
                )
        }));
        assert!(!switched_thread.turns.iter().any(|turn| {
            turn.id != "turn-3"
                && turn.items.iter().any(
                    |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == &switched_effective.id),
                )
        }));

        let mut rolled_back_items = vec![
            legacy_context("turn-1", "context A"),
            legacy_context("turn-2", "context B"),
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
                protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
            )),
        ];
        let rolled_back_facts = thread_service::legacy_init_context::project_legacy_init_context(
            &mut rolled_back_items,
        );
        let rolled_back_effective = effective_init_context_from_display_items(&rolled_back_items)
            .expect("rolled back legacy identity");
        assert_eq!(rolled_back_effective.effective_from_turn_id, "turn-1");
        let mut rolled_back_thread =
            build_thread_from_live_snapshot(thread_id, &live_snapshot_for_projection(thread_id));
        populate_thread_turns_for_persisted_read(&mut rolled_back_thread, &rolled_back_items);
        restore_legacy_init_context_display_fact(
            &mut rolled_back_thread,
            &rolled_back_facts,
            Some(&rolled_back_effective.id),
            Some(&rolled_back_effective.effective_from_turn_id),
        );
        assert!(rolled_back_thread.turns.iter().any(|turn| {
            turn.id == "turn-1"
                && turn.items.iter().any(
                    |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == &rolled_back_effective.id),
                )
        }));

        let mut canonical_thread =
            build_thread_from_live_snapshot(thread_id, &live_snapshot_for_projection(thread_id));
        canonical_thread.turns = vec![Turn {
            id: "typed-fact-turn".to_string(),
            items: vec![ThreadItem::InjectedContext {
                id: switched_effective.id.clone(),
                kind: Some(protocol::items::InjectedContextKind::Initialization),
                injection_reason: Some("initialization".to_string()),
                title: "Initialization Context".to_string(),
                preview: "typed tools preserved".to_string(),
                sections: vec![app_server_protocol::InjectedContextSection {
                    id: Some(format!("{}:tools", switched_effective.id)),
                    kind: "tools".to_string(),
                    channel: Some("developer".to_string()),
                    placement: Some("initialContext".to_string()),
                    order: Some(0),
                    label: "Tools".to_string(),
                    text: "canonical typed tools".to_string(),
                    structured: None,
                }],
            }],
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }];
        restore_legacy_init_context_display_fact(
            &mut canonical_thread,
            &switched_facts,
            Some(&switched_effective.id),
            Some(&switched_effective.effective_from_turn_id),
        );
        assert!(matches!(
            &canonical_thread.turns[0].items[0],
            ThreadItem::InjectedContext { sections, .. }
                if sections.len() == 1 && sections[0].text == "canonical typed tools"
        ));

        let mut colliding_non_context_thread =
            build_thread_from_live_snapshot(thread_id, &live_snapshot_for_projection(thread_id));
        colliding_non_context_thread.turns = vec![Turn {
            id: "turn-3".to_string(),
            items: vec![ThreadItem::Plan {
                id: switched_effective.id.clone(),
                text: "same id, different item kind".to_string(),
            }],
            items_view: TurnItemsView::Full,
            status: TurnStatus::Completed,
            error: None,
            started_at: None,
            completed_at: None,
            duration_ms: None,
        }];
        restore_legacy_init_context_display_fact(
            &mut colliding_non_context_thread,
            &switched_facts,
            Some(&switched_effective.id),
            Some(&switched_effective.effective_from_turn_id),
        );
        assert!(colliding_non_context_thread.turns[0].items.iter().any(
            |item| matches!(item, ThreadItem::Plan { id, .. } if id == &switched_effective.id)
        ));
        assert!(colliding_non_context_thread.turns[0].items.iter().any(
            |item| matches!(item, ThreadItem::InjectedContext { id, .. } if id == &switched_effective.id),
        ));
    }

    /// The cached path must be equivalent to the cold path.
    ///
    /// A speed win that silently drops or reorders turn content would be the
    /// worst possible outcome here, so compare the full projected payload, not
    /// just a cache-hit flag.
    ///
    /// This test passes the revision explicitly, so it cannot catch a handler
    /// that forgets to supply one. That wiring is pinned by the real-handler
    /// `thread_read_populates_and_hits_the_turn_projection_cache` test.
    #[test]
    fn cached_projection_matches_cold_projection() {
        let thread_id = ThreadId::new();
        // Two real turns, each with a boundary, an injected-context item and a
        // completion, so the projection produces multiple turns with items.
        let items: Vec<std::sync::Arc<RolloutItem>> = vec![
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: Some(1_700_000_000),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            ))),
            std::sync::Arc::new(turn_context(
                "turn-1",
                "context-a",
                protocol::items::InjectedContextKind::Initialization,
            )),
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::TurnComplete(
                protocol::protocol::TurnCompleteEvent {
                    turn_id: "turn-1".to_string(),
                    last_agent_message: None,
                    completed_at: Some(1_700_000_001),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            ))),
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-2".to_string(),
                    started_at: Some(1_700_000_002),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            ))),
            std::sync::Arc::new(turn_context(
                "turn-2",
                "context-b",
                protocol::items::InjectedContextKind::Initialization,
            )),
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::TurnComplete(
                protocol::protocol::TurnCompleteEvent {
                    turn_id: "turn-2".to_string(),
                    last_agent_message: None,
                    completed_at: Some(1_700_000_003),
                    duration_ms: None,
                    time_to_first_token_ms: None,
                },
            ))),
        ];
        let live_snapshot = live_snapshot_for_projection(thread_id);
        let cold_thread = project_thread_from_runtime_snapshots(
            thread_id,
            &live_snapshot,
            thread_service_api::LiveThreadDisplaySnapshot {
                items: items.clone(),
                ..Default::default()
            },
            /*include_turns*/ true,
        );
        let cached_thread = project_thread_from_runtime_snapshots_at_revision(
            thread_id,
            &live_snapshot,
            thread_service_api::LiveThreadDisplaySnapshot {
                items,
                items_revision: 42,
                ..Default::default()
            },
            /*include_turns*/ true,
            Some(42),
            /*timings*/ None,
        );

        assert!(
            cold_thread.turns.len() >= 2,
            "fixture must produce multiple turns, got {}",
            cold_thread.turns.len()
        );
        assert_eq!(
            cached_thread.turns, cold_thread.turns,
            "cached turns must match the cold projection exactly"
        );
        assert_eq!(
            cached_thread.active_command_items, cold_thread.active_command_items,
            "cached active command items must match the cold projection"
        );
        assert_eq!(
            cached_thread.active_subscription_items, cold_thread.active_subscription_items,
            "cached active subscription items must match the cold projection"
        );
    }

    /// The cached path must materialize `thread.turns` *before* the active
    /// command projection runs, or an in-progress command that only appears in
    /// the cached turns would be dropped from `activeCommandItems`. This pins
    /// that ordering with a turn that contains an in-progress `ExecCommandBegin`.
    #[test]
    fn cached_projection_keeps_in_progress_active_commands() {
        let thread_id = ThreadId::new();
        let items: Vec<std::sync::Arc<RolloutItem>> = vec![
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::TurnStarted(
                protocol::protocol::TurnStartedEvent {
                    turn_id: "turn-1".to_string(),
                    started_at: Some(1_700_000_000),
                    model_context_window: None,
                    collaboration_mode_kind: Default::default(),
                },
            ))),
            std::sync::Arc::new(RolloutItem::EventMsg(EventMsg::ExecCommandBegin(
                protocol::protocol::ExecCommandBeginEvent {
                    call_id: "call-1".to_string(),
                    started_at_ms: 1_700_000_001,
                    process_id: Some("process-1".to_string()),
                    turn_id: "turn-1".to_string(),
                    command: vec!["cargo".to_string(), "test".to_string()],
                    cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
                    parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                        cmd: "cargo test".to_string(),
                    }],
                    source: protocol::protocol::ExecCommandSource::Agent,
                    interaction_input: None,
                    notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
                },
            ))),
        ];
        let live_snapshot = live_snapshot_for_projection(thread_id);
        let cold_thread = project_thread_from_runtime_snapshots(
            thread_id,
            &live_snapshot,
            thread_service_api::LiveThreadDisplaySnapshot {
                items: items.clone(),
                ..Default::default()
            },
            /*include_turns*/ true,
        );
        let cached_thread = project_thread_from_runtime_snapshots_at_revision(
            thread_id,
            &live_snapshot,
            thread_service_api::LiveThreadDisplaySnapshot {
                items,
                items_revision: 77,
                ..Default::default()
            },
            /*include_turns*/ true,
            Some(77),
            /*timings*/ None,
        );

        let cold_active = cold_thread
            .active_command_items
            .as_ref()
            .expect("cold projection must set active command items");
        assert!(
            cold_active.iter().any(|item| matches!(
                item,
                ThreadItem::CommandExecution {
                    status: CommandExecutionStatus::InProgress,
                    ..
                }
            )),
            "fixture must produce an in-progress command in the cold projection"
        );
        assert_eq!(
            cached_thread.active_command_items, cold_thread.active_command_items,
            "the cached path must keep the in-progress active command items"
        );
    }

    fn stored_thread_for_filter(source: SessionSource, cwd: PathBuf) -> StoredThread {
        let timestamp = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).expect("timestamp");
        StoredThread {
            thread_id: ThreadId::new(),
            rollout_path: None,
            forked_from_id: None,
            agent_path: None,
            preview: "preview".to_string(),
            name: None,
            model_provider: "openai".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: timestamp,
            updated_at: timestamp,
            archived_at: None,
            cwd,
            cli_version: "0.0.0".to_string(),
            source,
            thread_source: None,
            root_thread_mode: None,
            system_thread: None,
            agent_nickname: None,
            agent_role: None,
            git_info: None,
            approval_mode: AskForApproval::OnRequest,
            sandbox_policy: SandboxPolicy::new_read_only_policy(),
            token_usage: None,
            first_user_message: None,
            thread_status: None,
            skills: Vec::new(),
            history: None,
        }
    }

    #[test]
    fn self_marker_ids_prefer_persisted_marker_over_display_name() {
        let mut marked = stored_thread_for_filter(SessionSource::Cli, test_path_buf("/workspace"));
        marked.system_thread = Some(protocol::protocol::SystemThreadKind::SelfProject);
        marked.name = Some("Self Project".to_string());

        let mut named = stored_thread_for_filter(SessionSource::Cli, test_path_buf("/workspace"));
        named.name = Some("/self".to_string());

        let other = stored_thread_for_filter(SessionSource::Cli, test_path_buf("/workspace"));

        let ids = self_marker_thread_ids(&[marked.clone(), named.clone(), other.clone()]);

        assert!(
            ids.contains(&marked.thread_id.to_string()),
            "a persisted systemThread marker must be recognized without the /self name"
        );
        assert!(
            ids.contains(&named.thread_id.to_string()),
            "legacy rows without the marker must still fall back to the /self name"
        );
        assert!(!ids.contains(&other.thread_id.to_string()));
        assert_eq!(ids.len(), 2);
    }

    fn thread_list_query_for_filter(
        source_kind_filter: Option<Vec<ThreadSourceKind>>,
        cwd_filters: Option<Vec<PathBuf>>,
    ) -> ThreadListQuery {
        ThreadListQuery {
            requested_page_size: 10,
            cursor: None,
            sort_key: StoreThreadSortKey::CreatedAt,
            sort_direction: SortDirection::Desc,
            model_providers: None,
            allowed_sources: Vec::new(),
            source_kind_filter,
            archived: false,
            cwd_filters,
            search_term: None,
            use_state_db_only: false,
        }
    }

    fn live_snapshot_for_projection(thread_id: ThreadId) -> LiveThreadSnapshot {
        LiveThreadSnapshot {
            info: thread_service_api::LiveThreadInfo {
                session_id: thread_id.into(),
                rollout_path: None,
            },
            config_snapshot: ThreadConfigSnapshot {
                model: "gpt-5".to_string(),
                model_provider_id: "openai".to_string(),
                service_tier: None,
                approval_policy: protocol::protocol::AskForApproval::OnRequest,
                approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
                permission_profile: protocol::models::PermissionProfile::Disabled,
                active_permission_profile: None,
                cwd: test_path_buf("/tmp").abs(),
                workspace_roots: Vec::new(),
                ephemeral: false,
                reasoning_effort: None,
                personality: None,
                session_source: protocol::protocol::SessionSource::Cli,
                root_agent_role: None,
                thread_source: None,
            },
        }
    }

    #[test]
    fn post_store_filter_matches_session_source_variants_without_enrichment() {
        let parent_thread_id = ThreadId::new();
        let cases = [
            (SessionSource::Cli, ThreadSourceKind::Cli),
            (SessionSource::VSCode, ThreadSourceKind::VsCode),
            (SessionSource::Exec, ThreadSourceKind::Exec),
            (SessionSource::Mcp, ThreadSourceKind::AppServer),
            (SessionSource::Unknown, ThreadSourceKind::Unknown),
            (
                SessionSource::SubAgent(SubAgentSource::Review),
                ThreadSourceKind::SubAgentReview,
            ),
            (
                SessionSource::SubAgent(SubAgentSource::Compact),
                ThreadSourceKind::SubAgentCompact,
            ),
            (
                SessionSource::SubAgent(SubAgentSource::Other("custom".to_string())),
                ThreadSourceKind::SubAgentOther,
            ),
            (
                SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None }),
                ThreadSourceKind::SubAgentThreadSpawn,
            ),
        ];

        for (source, expected_kind) in cases {
            let thread = stored_thread_for_filter(source, test_path_buf("/workspace"));
            assert!(
                thread_list_query_for_filter(Some(vec![expected_kind]), None)
                    .accepts_post_store_thread(&thread)
            );
        }
    }

    #[test]
    fn post_store_filter_ignores_thread_spawn_metadata_payload() {
        for nested_metadata in [false, true] {
            let source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: nested_metadata.then(|| "nested".to_string()), agent_role: nested_metadata.then(|| "nested-role".to_string()) });
            let mut thread = stored_thread_for_filter(source, test_path_buf("/workspace"));
            thread.agent_nickname = Some("top-level".to_string());
            thread.agent_role = Some("top-level-role".to_string());

            assert!(
                thread_list_query_for_filter(
                    Some(vec![ThreadSourceKind::SubAgentThreadSpawn]),
                    None,
                )
                .accepts_post_store_thread(&thread)
            );
            assert!(
                thread_list_query_for_filter(Some(vec![ThreadSourceKind::SubAgent]), None)
                    .accepts_post_store_thread(&thread)
            );
            assert!(
                !thread_list_query_for_filter(Some(vec![ThreadSourceKind::SubAgentReview]), None,)
                    .accepts_post_store_thread(&thread)
            );
        }
    }

    #[test]
    fn post_store_filter_preserves_source_then_cwd_predicates() {
        let cwd_a = test_path_buf("/workspace/a");
        let cwd_b = test_path_buf("/workspace/b");
        let query = thread_list_query_for_filter(
            Some(vec![ThreadSourceKind::Cli]),
            Some(vec![cwd_a.clone()]),
        );

        for (source, cwd, expected) in [
            (SessionSource::Cli, cwd_a.clone(), true),
            (SessionSource::Cli, cwd_b.clone(), false),
            (SessionSource::Exec, cwd_a, false),
            (SessionSource::Exec, cwd_b, false),
        ] {
            let thread = stored_thread_for_filter(source, cwd);
            assert_eq!(query.accepts_post_store_thread(&thread), expected);
        }

        let unfiltered = thread_list_query_for_filter(None, None);
        let thread = stored_thread_for_filter(SessionSource::Unknown, test_path_buf("/anywhere"));
        assert!(unfiltered.accepts_post_store_thread(&thread));
    }

    #[test]
    fn projected_active_commands_are_identical_with_and_without_turns() {
        let thread_id = ThreadId::new();
        let live_snapshot = LiveThreadSnapshot {
            info: thread_service_api::LiveThreadInfo {
                session_id: thread_id.into(),
                rollout_path: None,
            },
            config_snapshot: ThreadConfigSnapshot {
                model: "gpt-5".to_string(),
                model_provider_id: "openai".to_string(),
                service_tier: None,
                approval_policy: protocol::protocol::AskForApproval::OnRequest,
                approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
                permission_profile: protocol::models::PermissionProfile::Disabled,
                active_permission_profile: None,
                cwd: test_path_buf("/tmp").abs(),
                workspace_roots: Vec::new(),
                ephemeral: false,
                reasoning_effort: None,
                personality: None,
                session_source: protocol::protocol::SessionSource::Cli,
                root_agent_role: None,
                thread_source: None,
            },
        };
        let display_snapshot = thread_service_api::LiveThreadDisplaySnapshot {
            items: vec![std::sync::Arc::new(RolloutItem::EventMsg(
                EventMsg::ExecCommandBegin(protocol::protocol::ExecCommandBeginEvent {
                    call_id: "exec-running".to_string(),
                    started_at_ms: 1_000,
                    process_id: Some("process-1".to_string()),
                    turn_id: "turn-1".to_string(),
                    command: vec!["cargo".to_string(), "test".to_string()],
                    cwd: test_path_buf("/tmp").abs(),
                    parsed_cmd: vec![protocol::parse_command::ParsedCommand::Unknown {
                        cmd: "cargo test".to_string(),
                    }],
                    source: protocol::protocol::ExecCommandSource::Agent,
                    interaction_input: None,
                    notify_on: Some(protocol::protocol::ExecCommandNotifyOn::Exit),
                }),
            ))],
            presentation: thread_service_api::LiveThreadPresentationSnapshot {
                preview: "running command".to_string(),
                name: Some("Thread".to_string()),
                created_at: 1,
                updated_at: 2,
                cli_version: "0.0.0".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };

        let with_turns = project_thread_from_runtime_snapshots(
            thread_id,
            &live_snapshot,
            display_snapshot.clone(),
            true,
        );
        let without_turns = project_thread_from_runtime_snapshots(
            thread_id,
            &live_snapshot,
            display_snapshot,
            false,
        );
        let mut expected_without_turns = with_turns.clone();
        expected_without_turns.turns.clear();

        assert_eq!(
            without_turns.active_command_items,
            with_turns.active_command_items
        );
        assert_eq!(without_turns, expected_without_turns);
        assert!(!with_turns.turns.is_empty());
        assert!(without_turns.turns.is_empty());
    }

    #[tokio::test]
    async fn bounded_collection_runs_concurrently_and_preserves_row_order() {
        let active = Arc::new(AtomicUsize::new(0));
        let max_active = Arc::new(AtomicUsize::new(0));
        let barrier = Arc::new(Barrier::new(THREAD_LIST_READ_CONCURRENCY));
        let row_count = THREAD_LIST_READ_CONCURRENCY * 2;

        let rows =
            collect_bounded_ordered(0..row_count, THREAD_LIST_READ_CONCURRENCY, |row_index| {
                let active = Arc::clone(&active);
                let max_active = Arc::clone(&max_active);
                let barrier = Arc::clone(&barrier);
                async move {
                    let current = active.fetch_add(1, Ordering::SeqCst) + 1;
                    max_active.fetch_max(current, Ordering::SeqCst);
                    barrier.wait().await;
                    tokio::time::sleep(std::time::Duration::from_millis(
                        (row_count - row_index) as u64,
                    ))
                    .await;
                    active.fetch_sub(1, Ordering::SeqCst);
                    row_index
                }
            })
            .await;

        assert_eq!(rows, (0..row_count).collect::<Vec<_>>());
        assert_eq!(
            max_active.load(Ordering::SeqCst),
            THREAD_LIST_READ_CONCURRENCY
        );
    }

    #[test]
    fn owned_directory_preview_trim_preserves_unicode_content() {
        for (input, expected) in [
            ("", None),
            (" \t\n", None),
            ("\u{2003}\u{3000}", None),
            ("already trimmed", Some("already trimmed")),
            (" \ttrimmed\r\n", Some("trimmed")),
            ("\u{2003}你好 café\u{3000}", Some("你好 café")),
        ] {
            assert_eq!(
                trim_owned_nonempty(input.to_string()).as_deref(),
                expected,
                "input: {input:?}"
            );
        }
    }

    #[test]
    fn owned_directory_preview_trim_reuses_allocation() {
        let preview = String::from(" \u{2003}你好 café\u{3000} ");
        let allocation = preview.as_ptr();
        let capacity = preview.capacity();

        let trimmed = trim_owned_nonempty(preview).expect("preview should remain non-empty");

        assert_eq!(trimmed, "你好 café");
        assert_eq!(trimmed.as_ptr(), allocation);
        assert_eq!(trimmed.capacity(), capacity);
    }

    #[tokio::test]
    async fn bounded_collection_preserves_per_row_errors() {
        let rows = collect_bounded_ordered(0..4, 2, |row_index| async move {
            if row_index == 2 {
                Err("unavailable")
            } else {
                Ok(row_index)
            }
        })
        .await;

        assert_eq!(rows, vec![Ok(0), Ok(1), Err("unavailable"), Ok(3)]);
    }

    /// Loader double for the per-cwd agent-role config loads. It counts loads
    /// per cwd, tracks the peak number of concurrent loads, and can fail a
    /// designated cwd. A two-party barrier proves at least two loads overlap:
    /// with the old serial loop the first load would time out instead.
    struct AgentRoleConfigLoader {
        barrier: Option<Arc<Barrier>>,
        failing_cwd: Option<PathBuf>,
        loads_by_cwd: std::sync::Mutex<HashMap<PathBuf, usize>>,
        in_flight: AtomicUsize,
        max_in_flight: AtomicUsize,
        total_loads: AtomicUsize,
    }

    impl AgentRoleConfigLoader {
        fn new(barrier: Option<Arc<Barrier>>, failing_cwd: Option<PathBuf>) -> Arc<Self> {
            Arc::new(Self {
                barrier,
                failing_cwd,
                loads_by_cwd: std::sync::Mutex::new(HashMap::new()),
                in_flight: AtomicUsize::new(0),
                max_in_flight: AtomicUsize::new(0),
                total_loads: AtomicUsize::new(0),
            })
        }

        fn loads_for(&self, cwd: &Path) -> usize {
            self.loads_by_cwd
                .lock()
                .expect("loads_by_cwd")
                .get(cwd)
                .copied()
                .unwrap_or_default()
        }
    }

    impl config_service::ThreadConfigLoader for AgentRoleConfigLoader {
        fn load(
            &self,
            context: config_service::ThreadConfigContext,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<
                        Output = Result<
                            Vec<config_service::ThreadConfigSource>,
                            config_service::ThreadConfigLoadError,
                        >,
                    > + Send
                    + '_,
            >,
        > {
            Box::pin(async move {
                let cwd = context
                    .cwd
                    .as_ref()
                    .map(|cwd| cwd.to_path_buf())
                    .expect("thread config load always carries a cwd");
                self.total_loads.fetch_add(1, Ordering::SeqCst);
                *self
                    .loads_by_cwd
                    .lock()
                    .expect("loads_by_cwd")
                    .entry(cwd.clone())
                    .or_default() += 1;
                let current = self.in_flight.fetch_add(1, Ordering::SeqCst) + 1;
                self.max_in_flight.fetch_max(current, Ordering::SeqCst);
                if let Some(barrier) = self.barrier.as_ref() {
                    tokio::time::timeout(std::time::Duration::from_secs(5), barrier.wait())
                        .await
                        .expect("per-cwd config loads must overlap, not run serially");
                }
                self.in_flight.fetch_sub(1, Ordering::SeqCst);
                if self.failing_cwd.as_deref() == Some(cwd.as_path()) {
                    return Err(config_service::ThreadConfigLoadError::new(
                        config_service::ThreadConfigLoadErrorCode::Internal,
                        /*status_code*/ None,
                        "thread config unavailable",
                    ));
                }
                Ok(Vec::new())
            })
        }
    }

    fn role_thread(id: ThreadId, cwd: &Path, role: Option<&str>) -> Thread {
        let mut thread = recovery_thread(
            id,
            ThreadLifecycleStatus::completed(None),
            /*ephemeral*/ false,
        );
        thread.cwd = cwd.abs();
        thread.agent_role = role.map(str::to_string);
        thread
    }

    fn config_manager_with_loader(
        codex_home: &Path,
        loader: Arc<AgentRoleConfigLoader>,
    ) -> ConfigManager {
        ConfigManager::new(
            codex_home.to_path_buf(),
            Vec::new(),
            config_service::LoaderOverrides::without_managed_config_for_tests(),
            /*strict_config*/ false,
            config_service::CloudRequirementsLoader::default(),
            Arg0DispatchPaths::default(),
            loader,
        )
    }

    /// Acceptance A: distinct cwds load once each, and the loads overlap. The
    /// barrier makes a serial regression time out instead of silently passing,
    /// and the per-cwd counters make a "one load per thread" regression fail.
    #[tokio::test]
    async fn restart_recovery_agent_roles_load_per_cwd_concurrently_and_once() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let cwds = (0..6)
            .map(|index| {
                let cwd = temp_dir.path().join(format!("cwd-{index}"));
                std::fs::create_dir_all(&cwd).expect("cwd");
                cwd
            })
            .collect::<Vec<_>>();
        let loader = AgentRoleConfigLoader::new(Some(Arc::new(Barrier::new(2))), None);
        let config_manager = config_manager_with_loader(temp_dir.path(), Arc::clone(&loader));
        let thread_ids = (0..cwds.len()).map(|_| ThreadId::new()).collect::<Vec<_>>();
        let threads = thread_ids
            .iter()
            .zip(cwds.iter())
            .map(|(id, cwd)| role_thread(*id, cwd, Some("default")))
            .collect::<Vec<_>>();

        let known = restart_recovery_agent_role_known(&config_manager, &threads).await;

        assert!(
            loader.max_in_flight.load(Ordering::SeqCst) >= 2,
            "distinct cwds must load concurrently, saw peak {}",
            loader.max_in_flight.load(Ordering::SeqCst)
        );
        assert_eq!(loader.total_loads.load(Ordering::SeqCst), cwds.len());
        for (id, cwd) in thread_ids.iter().zip(cwds.iter()) {
            assert_eq!(loader.loads_for(cwd), 1, "cwd {cwd:?} must load once");
            // `default` is a built-in role, so it resolves for every cwd.
            assert_eq!(known.get(&id.to_string()), Some(&true));
        }
    }

    /// Dedup under concurrency: several threads sharing one cwd still load
    /// that cwd exactly once.
    #[tokio::test]
    async fn restart_recovery_agent_roles_loads_shared_cwd_once() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let shared_cwd = temp_dir.path().join("shared");
        std::fs::create_dir_all(&shared_cwd).expect("cwd");
        let loader = AgentRoleConfigLoader::new(None, None);
        let config_manager = config_manager_with_loader(temp_dir.path(), Arc::clone(&loader));
        let thread_ids = (0..5).map(|_| ThreadId::new()).collect::<Vec<_>>();
        let threads = thread_ids
            .iter()
            .map(|id| role_thread(*id, &shared_cwd, Some("default")))
            .collect::<Vec<_>>();

        let known = restart_recovery_agent_role_known(&config_manager, &threads).await;

        assert_eq!(loader.total_loads.load(Ordering::SeqCst), 1);
        assert_eq!(loader.loads_for(&shared_cwd), 1);
        for id in &thread_ids {
            assert_eq!(known.get(&id.to_string()), Some(&true));
        }
    }

    /// Acceptance B: a cwd whose config fails degrades to "unknown" (absent
    /// from the map) without fail-fast or affecting other cwds.
    #[tokio::test]
    async fn restart_recovery_agent_roles_failed_cwd_is_not_gated() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let good_cwd = temp_dir.path().join("good");
        let bad_cwd = temp_dir.path().join("bad");
        std::fs::create_dir_all(&good_cwd).expect("good cwd");
        std::fs::create_dir_all(&bad_cwd).expect("bad cwd");
        let loader = AgentRoleConfigLoader::new(None, Some(bad_cwd.clone()));
        let config_manager = config_manager_with_loader(temp_dir.path(), Arc::clone(&loader));
        let good_id = ThreadId::new();
        let bad_id = ThreadId::new();
        let unroled_id = ThreadId::new();
        let threads = vec![
            role_thread(good_id, &good_cwd, Some("default")),
            role_thread(bad_id, &bad_cwd, Some("default")),
            role_thread(unroled_id, &bad_cwd, None),
        ];

        let known = restart_recovery_agent_role_known(&config_manager, &threads).await;

        assert_eq!(known.get(&good_id.to_string()), Some(&true));
        assert_eq!(
            known.get(&bad_id.to_string()),
            None,
            "a failed cwd load must not gate its threads"
        );
        assert_eq!(known.get(&unroled_id.to_string()), None);
    }

    /// Acceptance C: threads without an `agent_role` trigger no config load.
    #[tokio::test]
    async fn restart_recovery_agent_roles_skips_loads_without_stored_roles() {
        let temp_dir = tempfile::tempdir().expect("tempdir");
        let cwd = temp_dir.path().join("cwd");
        std::fs::create_dir_all(&cwd).expect("cwd");
        let loader = AgentRoleConfigLoader::new(None, None);
        let config_manager = config_manager_with_loader(temp_dir.path(), Arc::clone(&loader));
        let threads = vec![
            role_thread(ThreadId::new(), &cwd, None),
            role_thread(ThreadId::new(), &cwd, None),
        ];

        let known = restart_recovery_agent_role_known(&config_manager, &threads).await;

        assert!(known.is_empty());
        assert_eq!(loader.total_loads.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn live_metadata_thread_ids_skip_cold_rows_and_preserve_evidence_order() {
        let first_cold = ThreadId::new();
        let first_live = ThreadId::new();
        let settled_live = ThreadId::new();
        let second_live = ThreadId::new();

        assert!(select_live_metadata_thread_ids(Vec::new()).is_empty());
        assert!(
            select_live_metadata_thread_ids([(first_cold, false), (settled_live, false),])
                .is_empty()
        );
        assert_eq!(
            select_live_metadata_thread_ids([
                (first_cold, false),
                (first_live, true),
                (settled_live, false),
                (second_live, true),
            ]),
            vec![first_live, second_live]
        );
    }

    #[test]
    fn live_metadata_git_info_is_planned_once_per_exact_cwd() {
        let cwd_cold = test_path_buf("/workspace/cold").abs();
        let cwd_a_first = test_path_buf("/workspace/a").abs();
        let cwd_b = test_path_buf("/workspace/b").abs();
        let cwd_a_duplicate = test_path_buf("/workspace/a").abs();
        let rows = [
            (&cwd_cold, false),
            (&cwd_a_first, true),
            (&cwd_b, true),
            (&cwd_a_duplicate, true),
        ];

        assert_eq!(
            select_live_metadata_cwds(rows),
            vec![cwd_a_first.clone(), cwd_b.clone()]
        );

        let git_a = ApiGitInfo {
            sha: Some("abc123".to_string()),
            branch: Some("main".to_string()),
            origin_url: Some("https://example.com/a.git".to_string()),
        };
        let live_git_info_by_cwd = HashMap::from([
            (cwd_a_first.clone(), Some(git_a.clone())),
            (cwd_b.clone(), None),
        ]);
        assert!(live_git_info_by_cwd.contains_key(&cwd_b));

        let projected = rows
            .into_iter()
            .map(|(cwd, has_live_metadata_evidence)| {
                live_git_info_for_thread(cwd, has_live_metadata_evidence, &live_git_info_by_cwd)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            projected,
            vec![None, Some(git_a.clone()), None, Some(git_a)]
        );
    }

    #[tokio::test]
    #[ignore = "manual 100-row latency benchmark"]
    #[expect(
        clippy::print_stderr,
        reason = "test emits bench/diagnostic timing output to stderr"
    )]
    async fn benchmark_100_row_bounded_collection() {
        const ROWS: usize = 100;
        const ROW_DELAY: std::time::Duration = std::time::Duration::from_millis(2);

        let serial_start = tokio::time::Instant::now();
        let serial = collect_bounded_ordered(0..ROWS, 1, |row_index| async move {
            tokio::time::sleep(ROW_DELAY).await;
            row_index
        })
        .await;
        let serial_elapsed = serial_start.elapsed();

        let bounded_start = tokio::time::Instant::now();
        let bounded = collect_bounded_ordered(
            0..ROWS,
            THREAD_LIST_READ_CONCURRENCY,
            |row_index| async move {
                tokio::time::sleep(ROW_DELAY).await;
                row_index
            },
        )
        .await;
        let bounded_elapsed = bounded_start.elapsed();

        assert_eq!(serial, bounded);
        assert!(bounded_elapsed < serial_elapsed);
        eprintln!(
            "100-row synthetic live-read latency: serial={serial_elapsed:?}, bounded({THREAD_LIST_READ_CONCURRENCY})={bounded_elapsed:?}"
        );
    }

    #[test]
    fn live_overlay_updated_at_advances_stored_timestamp() {
        let updated_at = live_overlay_updated_at(i64::MAX - 1);

        assert_eq!(updated_at, i64::MAX);
    }

    #[test]
    fn cold_list_projection_emits_only_semantic_lifecycle_statuses() {
        let cases = [
            (
                ThreadLifecycleStatus::NotLoaded,
                ThreadLifecycleStatus::completed(None),
            ),
            (
                ThreadLifecycleStatus::Initializing,
                ThreadLifecycleStatus::completed(None),
            ),
            (
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
            ),
            (
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Child,
                },
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Child,
                },
            ),
            (
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Command,
                },
            ),
            (
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                },
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::EventSubscription,
                },
            ),
            (
                ThreadLifecycleStatus::completed(Some("done".to_string())),
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ),
            (
                ThreadLifecycleStatus::system_error(Some("failed".to_string())),
                ThreadLifecycleStatus::system_error(Some("failed".to_string())),
            ),
        ];

        for (persisted, expected) in cases {
            let projected = cold_thread_lifecycle_status(&persisted);
            assert_eq!(projected, expected);
            assert!(
                !matches!(projected, ThreadLifecycleStatus::NotLoaded),
                "thread/list must not expose backend loaded state"
            );
        }
    }

    #[test]
    fn list_output_never_exposes_backend_only_lifecycle() {
        // The final fold must map every backend-only state to a user-facing one
        // while leaving all durable semantic states untouched.
        assert_eq!(
            settle_list_lifecycle_status(ThreadLifecycleStatus::NotLoaded),
            ThreadLifecycleStatus::completed(None),
        );
        assert_eq!(
            settle_list_lifecycle_status(ThreadLifecycleStatus::Initializing),
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
        );

        let preserved = [
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::WaitingOnApproval],
            },
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Child,
            },
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Command,
            },
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            },
            ThreadLifecycleStatus::completed(Some("done".to_string())),
            ThreadLifecycleStatus::errored(Some("failed".to_string())),
            ThreadLifecycleStatus::system_error(Some("runtime failed".to_string())),
        ];
        for status in preserved {
            let settled = settle_list_lifecycle_status(status.clone());
            assert_eq!(
                settled, status,
                "durable lifecycle must pass through unchanged"
            );
            assert!(
                !matches!(
                    settled,
                    ThreadLifecycleStatus::NotLoaded | ThreadLifecycleStatus::Initializing
                ),
                "thread/list output must never be a backend-only lifecycle"
            );
        }
    }

    #[test]
    fn complete_runtime_ignores_stale_running_agent_status() {
        let overlay = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::completed(None),
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::Running),
            Some(ThreadRuntimeStatus::Complete),
            false,
        );

        assert_eq!(overlay.status, ThreadLifecycleStatus::completed(None));
        assert!(!overlay.has_live_in_progress_turn);
        assert!(!overlay.has_live_metadata_evidence);
    }

    #[test]
    fn missing_runtime_ignores_running_agent_status_without_active_turn() {
        let overlay = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::completed(None),
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::Running),
            None,
            false,
        );

        assert_eq!(overlay.status, ThreadLifecycleStatus::completed(None));
        assert!(!overlay.has_live_in_progress_turn);
        assert!(!overlay.has_live_metadata_evidence);
    }

    #[test]
    fn active_runtime_reopens_completed_lifecycle() {
        let overlay = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::completed(None),
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::Running),
            Some(ThreadRuntimeStatus::Active),
            false,
        );

        assert_eq!(
            overlay.status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            }
        );
        assert!(overlay.has_live_in_progress_turn);
        assert!(overlay.has_live_metadata_evidence);
    }

    #[test]
    fn waiting_runtime_reopens_completed_lifecycle() {
        let overlay = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::completed(None),
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::Running),
            Some(ThreadRuntimeStatus::IdleWaitChild),
            false,
        );

        assert_eq!(
            overlay.status,
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Child,
            }
        );
        assert!(!overlay.has_live_in_progress_turn);
        assert!(overlay.has_live_metadata_evidence);
    }

    #[test]
    fn loaded_runtime_activity_and_outcome_matrix_is_authoritative() {
        let stale_statuses = [
            ThreadLifecycleStatus::NotLoaded,
            ThreadLifecycleStatus::Initializing,
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::EventSubscription,
            },
            ThreadLifecycleStatus::completed(Some("old completion".to_string())),
            ThreadLifecycleStatus::errored(Some("old failure".to_string())),
            ThreadLifecycleStatus::system_error(Some("old system error".to_string())),
        ];
        for stored in stale_statuses {
            let active = live_thread_lifecycle_overlay_from_facts(
                stored.clone(),
                ThreadLifecycleStatus::NotLoaded,
                Some(&AgentStatus::Running),
                Some(ThreadRuntimeStatus::Active),
                false,
            );
            assert_eq!(
                active.status,
                ThreadLifecycleStatus::Active {
                    active_flags: vec![ThreadLifecycleActiveFlag::Running],
                },
                "live active runtime must reopen {stored:?}"
            );

            let waiting = live_thread_lifecycle_overlay_from_facts(
                stored,
                ThreadLifecycleStatus::NotLoaded,
                Some(&AgentStatus::Running),
                Some(ThreadRuntimeStatus::IdleWaitChild),
                false,
            );
            assert_eq!(
                waiting.status,
                ThreadLifecycleStatus::Waiting {
                    reason: ThreadLifecycleWaitReason::Child,
                }
            );
        }

        for stale in [
            ThreadLifecycleStatus::NotLoaded,
            ThreadLifecycleStatus::Initializing,
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            ThreadLifecycleStatus::Waiting {
                reason: ThreadLifecycleWaitReason::Command,
            },
        ] {
            let settled = live_thread_lifecycle_overlay_from_facts(
                stale.clone(),
                ThreadLifecycleStatus::NotLoaded,
                Some(&AgentStatus::Running),
                Some(ThreadRuntimeStatus::Complete),
                false,
            );
            assert_eq!(
                settled.status,
                ThreadLifecycleStatus::completed(None),
                "complete runtime must clear stale activity metadata: {stale:?}"
            );
        }

        for (agent_status, expected) in [
            (
                AgentStatus::Completed(Some("done".to_string())),
                ThreadLifecycleStatus::completed(Some("done".to_string())),
            ),
            (
                AgentStatus::Errored("failed".to_string()),
                ThreadLifecycleStatus::errored(Some("failed".to_string())),
            ),
            (
                AgentStatus::Interrupted,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Interrupted,
                },
            ),
            (
                AgentStatus::Shutdown,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Shutdown,
                },
            ),
        ] {
            let settled = live_thread_lifecycle_overlay_from_facts(
                ThreadLifecycleStatus::Active {
                    active_flags: Vec::new(),
                },
                ThreadLifecycleStatus::NotLoaded,
                Some(&agent_status),
                Some(ThreadRuntimeStatus::Complete),
                false,
            );
            assert_eq!(settled.status, expected);
        }

        let initializing = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::NotLoaded,
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::PendingInit),
            None,
            false,
        );
        assert_eq!(initializing.status, ThreadLifecycleStatus::Initializing);

        let initializing_with_active_runtime = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            Some(&AgentStatus::PendingInit),
            Some(ThreadRuntimeStatus::Active),
            false,
        );
        assert_eq!(
            initializing_with_active_runtime.status,
            ThreadLifecycleStatus::Initializing
        );
        assert!(!initializing_with_active_runtime.has_live_in_progress_turn);

        for active_flags in [
            vec![ThreadLifecycleActiveFlag::WaitingOnApproval],
            vec![ThreadLifecycleActiveFlag::WaitingOnUserInput],
            vec![
                ThreadLifecycleActiveFlag::Running,
                ThreadLifecycleActiveFlag::WaitingOnApproval,
            ],
        ] {
            let active = live_thread_lifecycle_overlay_from_facts(
                ThreadLifecycleStatus::completed(None),
                ThreadLifecycleStatus::Active {
                    active_flags: active_flags.clone(),
                },
                Some(&AgentStatus::Running),
                Some(ThreadRuntimeStatus::Active),
                true,
            );
            assert_eq!(
                active.status,
                ThreadLifecycleStatus::Active { active_flags }
            );
        }

        let not_found = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            ThreadLifecycleStatus::NotLoaded,
            Some(&AgentStatus::NotFound),
            Some(ThreadRuntimeStatus::Complete),
            false,
        );
        assert_eq!(not_found.status, ThreadLifecycleStatus::completed(None));

        let completed_runtime_preserves_durable_failure = live_thread_lifecycle_overlay_from_facts(
            ThreadLifecycleStatus::errored(Some("failed".to_string())),
            ThreadLifecycleStatus::Active {
                active_flags: vec![ThreadLifecycleActiveFlag::Running],
            },
            Some(&AgentStatus::NotFound),
            Some(ThreadRuntimeStatus::Complete),
            false,
        );
        assert_eq!(
            completed_runtime_preserves_durable_failure.status,
            ThreadLifecycleStatus::errored(Some("failed".to_string()))
        );
    }
}

#[cfg(test)]
mod live_restart_history_cache_tests {
    use super::*;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::RolloutLine;
    use protocol::protocol::SessionMeta;
    use protocol::protocol::SessionMetaLine;
    use protocol::protocol::TurnAbortReason;
    use protocol::protocol::TurnAbortedEvent;
    use protocol::protocol::TurnStartedEvent;
    use protocol::protocol::UserMessageEvent;
    use std::io::Write;
    use thread_store::LocalThreadStore;
    use thread_store::LocalThreadStoreConfig;
    use utils_absolute_path::test_support::PathBufExt;
    use utils_absolute_path::test_support::test_path_buf;

    fn line(item: RolloutItem) -> String {
        let line = RolloutLine {
            timestamp: "2025-01-03T12:00:00Z".to_string(),
            item,
        };
        format!(
            "{}\n",
            serde_json::to_string(&line).expect("serialize line")
        )
    }

    fn turn_started(turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnStarted(TurnStartedEvent {
            turn_id: turn_id.to_string(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: Default::default(),
        }))
    }

    fn user_message(message: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: message.to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        }))
    }

    fn runtime_restart_abort(turn_id: &str) -> RolloutItem {
        RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
            turn_id: Some(turn_id.to_string()),
            reason: TurnAbortReason::Interrupted,
            completed_at: None,
            duration_ms: None,
        }))
    }

    fn append(path: &Path, item: RolloutItem) {
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(path)
            .expect("open rollout for append");
        file.write_all(line(item).as_bytes()).expect("append line");
        file.flush().expect("flush");
    }

    /// Writes a rollout the store can discover by thread id, then returns the
    /// store and the file path.
    fn store_with_rollout(thread_id: ThreadId) -> (tempfile::TempDir, LocalThreadStore, PathBuf) {
        let dir = tempfile::tempdir().expect("tempdir");
        let day_dir = dir.path().join("sessions/2025/01/03");
        std::fs::create_dir_all(&day_dir).expect("day dir");
        let path = day_dir.join(format!("rollout-2025-01-03T12-00-00-{thread_id}.jsonl"));

        let meta = SessionMetaLine {
            meta: SessionMeta {
                id: thread_id,
                timestamp: "2025-01-03T12:00:00Z".to_string(),
                cwd: dir.path().to_path_buf(),
                originator: "test".to_string(),
                cli_version: "test".to_string(),
                ..SessionMeta::default()
            },
            git: None,
        };
        let mut contents = line(RolloutItem::SessionMeta(meta));
        contents.push_str(&line(user_message("first")));
        contents.push_str(&line(turn_started("turn-1")));
        std::fs::write(&path, contents).expect("write rollout");

        let store = LocalThreadStore::new(
            LocalThreadStoreConfig {
                codex_home: dir.path().to_path_buf(),
                sqlite_home: dir.path().to_path_buf(),
                default_model_provider_id: "test-provider".to_string(),
            },
            /*state_db*/ None,
        );
        (dir, store, path)
    }

    async fn uncached(
        store: &LocalThreadStore,
        thread_id: ThreadId,
    ) -> Vec<app_server_protocol::RuntimeRestartHistoryEvent> {
        let items = read_persisted_history(store, thread_id)
            .await
            .expect("read persisted history");
        runtime_restart_history(&items)
    }

    /// The cold `thread/read` path derives restart history from the items a full
    /// `load_rollout_snapshot` produced, while every other path folds the
    /// segment with `read_restart_history_items`. Both must project to exactly
    /// the same events over a rollout mixing restart events with noise
    /// (token counts, response items, an ordinary turn abort).
    #[tokio::test]
    async fn full_snapshot_and_narrow_fold_project_to_the_same_restart_history() {
        let thread_id = ThreadId::new();
        let (_dir, store, path) = store_with_rollout(thread_id);
        append(&path, runtime_restart_abort("turn-1"));
        append(&path, turn_started("turn-2"));
        append(&path, user_message("second"));
        // Ordinary (non-restart) abort: must be dropped by both paths. A user
        // Stop is `Cancelled`, distinct from a resumable `Interrupted`.
        append(
            &path,
            RolloutItem::EventMsg(EventMsg::TurnAborted(TurnAbortedEvent {
                turn_id: Some("turn-2".to_string()),
                reason: TurnAbortReason::Cancelled,
                completed_at: None,
                duration_ms: None,
            })),
        );
        // Noise that neither projection should surface.
        append(
            &path,
            RolloutItem::EventMsg(EventMsg::TokenCount(protocol::protocol::TokenCountEvent {
                info: None,
                rate_limits: None,
                cache_usage: None,
            })),
        );
        append(
            &path,
            RolloutItem::ResponseItem(ResponseItem::Message {
                id: None,
                role: "assistant".to_string(),
                content: vec![protocol::models::ContentItem::OutputText {
                    text: "noise".to_string(),
                }],
                phase: None,
            }),
        );

        let snapshot = rollout::RolloutRecorder::load_rollout_snapshot(&path)
            .await
            .expect("full snapshot");
        let from_full_parse = runtime_restart_history(&snapshot.items);
        let from_narrow_fold = uncached(&store, thread_id).await;

        assert_eq!(
            from_full_parse, from_narrow_fold,
            "full-parse projection must equal the narrow fold"
        );
        // Sanity: the projection keeps the restart events and drops the noise.
        // The fixture already seeds one user message + one turn started; the
        // appended runtime-restart abort, turn started, and user message add
        // three more. The ordinary abort, token count, and response item drop.
        assert_eq!(
            from_full_parse.len(),
            5,
            "seeded user+turn plus abort+turn+user"
        );
        assert!(matches!(
            from_full_parse.last().expect("last").event_type,
            app_server_protocol::RuntimeRestartHistoryEventType::UserMessage
        ));
    }

    /// The cached path must produce byte-for-byte the same history the uncached
    /// read produces, on a real store and a real rollout file.
    #[tokio::test]
    async fn cached_history_matches_uncached_read_field_for_field() {
        let thread_id = ThreadId::new();
        let (_dir, store, path) = store_with_rollout(thread_id);
        let cache = restart_history_cache::RestartHistoryCache::default();
        let hits_before = cache.hit_count();

        let first = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        let second = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        assert_eq!(
            cache.hit_count(),
            hits_before + 1,
            "the second read of an unchanged segment must be a cache hit"
        );
        let direct = uncached(&store, thread_id).await;

        assert_eq!(first, direct, "cache must match the uncached projection");
        assert_eq!(
            second, direct,
            "a cache hit must match the uncached projection"
        );
        assert_eq!(first.len(), 2, "one user message and one turn started");
    }

    /// A newly persisted restart event must invalidate the cache: the next read
    /// has to observe it, and still equal the uncached projection.
    #[tokio::test]
    async fn a_new_persisted_event_is_visible_on_the_next_read() {
        let thread_id = ThreadId::new();
        let (_dir, store, path) = store_with_rollout(thread_id);
        let cache = restart_history_cache::RestartHistoryCache::default();

        let before = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        assert_eq!(before.len(), 2);

        append(&path, runtime_restart_abort("turn-1"));
        let hits_before = cache.hit_count();

        let after = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        assert_eq!(
            cache.hit_count(),
            hits_before,
            "a grown rollout must not be served from the previous cache entry"
        );
        assert_eq!(
            after.len(),
            3,
            "a new restart event must not be served from the previous cache entry"
        );
        assert_eq!(
            after,
            uncached(&store, thread_id).await,
            "the invalidated read must still match the uncached projection"
        );
        assert!(matches!(
            after.last().expect("last event").event_type,
            app_server_protocol::RuntimeRestartHistoryEventType::Interruption
        ));
    }

    /// A cold (not-yet-cached) read must still return the complete history.
    #[tokio::test]
    async fn a_cold_read_returns_the_complete_history() {
        let thread_id = ThreadId::new();
        let (_dir, store, path) = store_with_rollout(thread_id);
        append(&path, turn_started("turn-2"));
        append(&path, user_message("second"));
        let cache = restart_history_cache::RestartHistoryCache::default();
        let hits_before = cache.hit_count();

        let cached = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        assert_eq!(
            cache.hit_count(),
            hits_before,
            "a cold read must build, not hit"
        );
        assert_eq!(cached.len(), 4, "cold read must replay the whole segment");
        assert_eq!(cached, uncached(&store, thread_id).await);
    }

    /// Rollback is an appended event, so the file grows and the cache misses.
    /// The projected history must stay correct across it.
    #[tokio::test]
    async fn rollback_invalidates_and_keeps_the_projection_correct() {
        let thread_id = ThreadId::new();
        let (_dir, store, path) = store_with_rollout(thread_id);
        let cache = restart_history_cache::RestartHistoryCache::default();

        let before = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");

        append(
            &path,
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(
                protocol::protocol::ThreadRolledBackEvent { num_turns: 1 },
            )),
        );
        append(&path, turn_started("turn-2"));
        let hits_before = cache.hit_count();

        let after = read_live_restart_history_cached_with(&cache, &store, thread_id, Some(&path))
            .await
            .expect("cached read");
        assert_eq!(
            cache.hit_count(),
            hits_before,
            "a rollback append must invalidate the cached history"
        );
        assert_ne!(after, before, "rollback must invalidate the cached history");
        assert_eq!(
            after,
            uncached(&store, thread_id).await,
            "post-rollback history must match the uncached projection"
        );
        assert_eq!(after.len(), 3, "rollback itself is not a restart event");
    }

    fn active_command_item(
        id: &str,
        process_id: Option<&str>,
        status: CommandExecutionStatus,
    ) -> ThreadItem {
        ThreadItem::CommandExecution {
            id: id.to_string(),
            command: "cargo test".to_string(),
            cwd: test_path_buf("/tmp").abs(),
            process_id: process_id.map(str::to_string),
            source: app_server_protocol::CommandExecutionSource::Agent,
            status,
            notify_on: Some(app_server_protocol::CommandExecutionNotifyOn::Exit),
            command_actions: Vec::new(),
            aggregated_output: None,
            exit_code: None,
            duration_ms: None,
            created_at_ms: None,
        }
    }

    fn thread_with_active_commands(items: Vec<ThreadItem>) -> Thread {
        Thread {
            id: "thread-1".to_string(),
            session_id: "session-1".to_string(),
            forked_from_id: None,
            preview: "preview".to_string(),
            ephemeral: false,
            model_provider: "test-provider".to_string(),
            model: None,
            reasoning_effort: None,
            created_at: 0,
            updated_at: 0,
            lifecycle_status: ThreadLifecycleStatus::Active {
                active_flags: Vec::new(),
            },
            path: None,
            cwd: utils_absolute_path::test_support::test_path_buf("/tmp").abs(),
            cli_version: "0.0.0".to_string(),
            source: app_server_protocol::SessionSource::Cli.into(),
            thread_source: None,
            agent_nickname: None,
            agent_role: None,
            git_info: None,
            name: None,
            skills: Vec::new(),
            token_usage: None,
            context_usage: None,
            cache_usage: None,
            stats: None,
            turns: Vec::new(),
            active_subscription_items: None,
            active_command_items: Some(items),
            pending_input: None,
        }
    }

    #[test]
    fn retain_running_active_command_items_keeps_only_live_processes() {
        let running =
            active_command_item("running", Some("100"), CommandExecutionStatus::InProgress);
        let stale = active_command_item("stale", Some("200"), CommandExecutionStatus::InProgress);
        let no_process =
            active_command_item("no-process", None, CommandExecutionStatus::InProgress);
        let unparseable = active_command_item(
            "unparseable",
            Some("proc-42"),
            CommandExecutionStatus::InProgress,
        );
        let completed =
            active_command_item("completed", Some("300"), CommandExecutionStatus::Completed);
        let mut thread = thread_with_active_commands(vec![
            running.clone(),
            stale,
            no_process.clone(),
            unparseable.clone(),
            completed.clone(),
        ]);

        retain_running_active_command_items(&mut thread, &[100]);

        assert_eq!(
            thread.active_command_items,
            Some(vec![running, no_process, unparseable, completed]),
            "only in-progress items whose numeric process id is not running are dropped"
        );
    }

    #[test]
    fn retain_running_active_command_items_leaves_absent_field_absent() {
        let mut thread = thread_with_active_commands(Vec::new());
        thread.active_command_items = None;

        retain_running_active_command_items(&mut thread, &[]);

        assert_eq!(thread.active_command_items, None);
    }

    /// Only `live_running_command_process_ids` is exercised here; the rest of
    /// the trait surface is irrelevant to display reconciliation.
    struct StaticRunningCommands {
        running_process_ids: Vec<i32>,
        lookups: std::sync::atomic::AtomicUsize,
    }

    impl StaticRunningCommands {
        fn new(running_process_ids: Vec<i32>) -> Self {
            Self {
                running_process_ids,
                lookups: std::sync::atomic::AtomicUsize::new(0),
            }
        }
    }

    impl thread_service_api::LiveThreadInspectionRuntime for StaticRunningCommands {
        fn live_running_command_process_ids(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, Vec<i32>> {
            self.lookups
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let running = self.running_process_ids.clone();
            Box::pin(async move { running })
        }

        fn list_live_thread_ids(
            &self,
        ) -> thread_service_api::ThreadServiceFuture<'_, Vec<ThreadId>> {
            unimplemented!("not used by display reconciliation")
        }

        fn is_live_thread_loaded(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<'_, bool> {
            unimplemented!("not used by display reconciliation")
        }

        fn live_thread_info(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadInfo>,
        > {
            unimplemented!("not used by display reconciliation")
        }

        fn live_thread_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadSnapshot>,
        > {
            unimplemented!("not used by display reconciliation")
        }

        fn live_thread_config_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::ThreadConfigSnapshot>,
        > {
            unimplemented!("not used by display reconciliation")
        }

        fn live_thread_config_refresh_snapshot(
            &self,
            _thread_id: ThreadId,
        ) -> thread_service_api::ThreadServiceFuture<
            '_,
            protocol::error::ProtocolResult<thread_service_api::LiveThreadConfigRefreshSnapshot>,
        > {
            unimplemented!("not used by display reconciliation")
        }

        fn live_thread_feature_enabled(
            &self,
            _thread_id: ThreadId,
            _feature: features::Feature,
        ) -> thread_service_api::ThreadServiceFuture<'_, protocol::error::ProtocolResult<bool>>
        {
            unimplemented!("not used by display reconciliation")
        }
    }

    #[tokio::test]
    async fn reconcile_drops_in_progress_items_whose_process_is_gone() {
        let running =
            active_command_item("running", Some("100"), CommandExecutionStatus::InProgress);
        let stale = active_command_item("stale", Some("200"), CommandExecutionStatus::InProgress);
        let mut thread = thread_with_active_commands(vec![running.clone(), stale]);
        let runtime = StaticRunningCommands::new(vec![100]);

        reconcile_active_command_items_with_live_processes(&runtime, ThreadId::new(), &mut thread)
            .await;

        assert_eq!(thread.active_command_items, Some(vec![running]));
    }

    #[tokio::test]
    async fn reconcile_skips_runtime_lookup_without_process_bound_items() {
        let completed =
            active_command_item("completed", Some("300"), CommandExecutionStatus::Completed);
        let mut thread = thread_with_active_commands(vec![completed.clone()]);
        let runtime = StaticRunningCommands::new(Vec::new());

        reconcile_active_command_items_with_live_processes(&runtime, ThreadId::new(), &mut thread)
            .await;

        assert_eq!(thread.active_command_items, Some(vec![completed]));
        assert_eq!(
            runtime.lookups.load(std::sync::atomic::Ordering::Relaxed),
            0,
            "no process-bound in-progress item means no runtime lookup"
        );
    }
}
