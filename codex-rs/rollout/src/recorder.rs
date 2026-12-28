//! Persist Codex session rollouts (.jsonl) so sessions can be replayed or inspected later.

use std::collections::HashSet;
use std::fs;
use std::fs::File;
use std::io::BufRead;
use std::io::Error as IoError;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use chrono::SecondsFormat;
use protocol::ThreadId;
use protocol::dynamic_tools::DynamicToolSpec;
use protocol::models::BaseInstructions;
use serde_json::Value;
use time::OffsetDateTime;
use time::format_description::FormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use tokio::io::AsyncBufReadExt;
use tokio::io::AsyncReadExt;
use tokio::io::AsyncSeekExt;
use tokio::io::AsyncWriteExt;
use tokio::sync::mpsc;
use tokio::sync::mpsc::Sender;
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tracing::error;
#[cfg(any(test, feature = "test-support"))]
use tracing::info;
use tracing::trace;
use tracing::warn;

use super::ARCHIVED_SESSIONS_SUBDIR;
use super::SESSIONS_SUBDIR;
use super::layout;
use super::list::Cursor;
use super::list::HeadSummaryAccumulator;
use super::list::SortDirection;
use super::list::ThreadItem;
use super::list::ThreadListConfig;
use super::list::ThreadSortKey;
use super::list::ThreadsPage;
use super::list::get_threads;
use super::list::get_threads_in_root;
use super::list::resume_head_line_is_inert;
use crate::config::RolloutConfigView;
use crate::default_client::originator;
use crate::state_db;
use crate::state_db::StateDbHandle;
use git_info::collect_git_info;
use git_info::get_git_repo_root;
use protocol::protocol::CompactedItem;
use protocol::protocol::GitInfo as ProtocolGitInfo;
#[cfg(any(test, feature = "test-support"))]
use protocol::protocol::InitialHistory;
#[cfg(any(test, feature = "test-support"))]
use protocol::protocol::ResumedHistory;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMeta;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadSource;
use state_api::StateDbRuntime;

/// Writes canonical session rollout items to JSONL.
///
/// Rollouts are recorded as JSONL and can be inspected with tools such as:
///
/// ```ignore
/// $ jq -C . ~/.morpheus/sessions/rollout-2025-05-07T17-24-21-5973b6c0-94b8-487b-a530-2aeb6098ae0e.jsonl
/// $ fx ~/.morpheus/sessions/rollout-2025-05-07T17-24-21-5973b6c0-94b8-487b-a530-2aeb6098ae0e.jsonl
/// ```
#[derive(Clone)]
pub struct RolloutRecorder {
    tx: Sender<RolloutCmd>,
    writer_task: Arc<RolloutWriterTask>,
    current_rollout_path: Arc<Mutex<PathBuf>>,
}

/// Process-wide monotonic token for one live writer's open segment lifecycle.
///
/// A token changes whenever a recorder is created, its writer reopens the file
/// after an error, or it switches to a new segment. Live rollouts are
/// append-only: production writes append complete JSONL records without
/// rewriting existing bytes, and callers may reuse a previously parsed prefix
/// while scanning only the appended suffix. This token is not a filesystem
/// rewrite detector; callers must not use the incremental path when a live
/// segment can be truncated or rewritten externally. A missing token means no
/// live writer proves the append-only invariant.
static NEXT_WRITER_GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_writer_generation() -> u64 {
    NEXT_WRITER_GENERATION.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug)]
#[non_exhaustive]
pub struct RolloutSnapshot {
    pub items: Vec<RolloutItem>,
    pub thread_id: Option<ThreadId>,
    /// Number of malformed lines rejected while producing this snapshot.
    ///
    /// The full scan counts every malformed line in the file. The loaded-resume
    /// projection only reads the head prefix and the tail region it scans, so it
    /// counts malformed lines in those regions only; a malformed line in the
    /// unread middle is not counted. No caller of the loaded-resume projection
    /// branches on this value; the full scan's value feeds the backfill metric.
    pub parse_errors: usize,
    pub thread_item: Option<ThreadItem>,
    pub session_meta_line: Option<SessionMetaLine>,
    /// Fast-path hit counts observed by the parse that produced this snapshot.
    ///
    /// Carried on the snapshot rather than in a thread-local: the full parse
    /// now runs on the blocking pool, so a thread-local would be bumped on the
    /// pool thread while the test asserts on its own thread. Test-only, so the
    /// field and its increments vanish from release builds.
    #[cfg(test)]
    pub(crate) parse_counters: RolloutParseCounters,
}

/// Result of scanning a restart-history segment from a byte offset.
///
/// `complete_items` are selected from newline-terminated lines, while
/// `tail_items` are selected from a final line that has not been terminated by
/// `\n` yet. `consumed_offset` is the absolute byte offset just after the last
/// complete line, so a later incremental scan can start there and reparse the
/// pending tail together with whatever was appended after it.
#[derive(Debug, Default)]
pub struct RestartHistoryChunk {
    /// Items selected from newline-terminated lines scanned in this chunk.
    pub complete_items: Vec<RolloutItem>,
    /// Items selected from the final line when it has no trailing newline.
    pub tail_items: Vec<RolloutItem>,
    /// Absolute byte offset just after the last newline-terminated line.
    pub consumed_offset: u64,
    /// Whether the file ended with a line that has no trailing newline.
    pub has_unterminated_tail: bool,
    /// File length observed when the scan finished. Callers that cache by a
    /// previously statted length can compare this to detect concurrent growth.
    pub file_len: u64,
}

/// Test-only fast-path hit counts for one rollout parse.
#[cfg(test)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct RolloutParseCounters {
    /// `turn_context` lines shrunk before the full parse.
    pub(crate) fast_shrink_hits: usize,
    /// Shrinks proven by the byte-identical-remainder shortcut.
    pub(crate) byte_shrink_hits: usize,
    /// Loaded-resume head lines skipped without decoding.
    pub(crate) inert_head_skips: usize,
}

#[derive(Clone)]
pub enum RolloutRecorderParams {
    Create {
        conversation_id: ThreadId,
        forked_from_id: Option<ThreadId>,
        source: SessionSource,
        thread_source: Option<ThreadSource>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        root_agent_role: Option<String>,
        root_agent_path: Option<String>,
        base_instructions: BaseInstructions,
        dynamic_tools: Vec<DynamicToolSpec>,
    },
    Resume {
        path: PathBuf,
    },
}

enum RolloutCmd {
    AddItems(Vec<RolloutItem>),
    /// Provide a pre-collected git snapshot for the first `session_meta` write.
    ///
    /// `Some(git)` means "use this snapshot verbatim"; the inner `None` means
    /// "the cwd is not a git repo / collection already decided there is no
    /// git". When this command is never sent, the recorder collects git itself
    /// on first write, preserving legacy behavior.
    SetInitialGit(Option<ProtocolGitInfo>),
    Persist {
        ack: oneshot::Sender<std::io::Result<()>>,
    },
    /// Ensure all prior writes are processed; respond when flushed.
    Flush {
        ack: oneshot::Sender<std::io::Result<()>>,
    },
    Shutdown {
        ack: oneshot::Sender<std::io::Result<()>>,
    },
}

/// Observable state for the background rollout writer task.
struct RolloutWriterTask {
    handle: Mutex<Option<JoinHandle<()>>>,
    terminal_failure: Mutex<Option<Arc<IoError>>>,
    generation: AtomicU64,
}

impl RolloutWriterTask {
    /// Create task observability state before spawning the writer.
    fn new() -> Self {
        Self {
            handle: Mutex::new(None),
            terminal_failure: Mutex::new(None),
            generation: AtomicU64::new(next_writer_generation()),
        }
    }

    /// Store the spawned task handle so it remains owned for the lifetime of recorder clones.
    fn set_handle(&self, handle: JoinHandle<()>) {
        let mut guard = self
            .handle
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(handle);
    }

    /// Remember a terminal task failure for future recorder API calls.
    fn mark_failed(&self, err: &IoError) {
        let mut guard = self
            .terminal_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = Some(Arc::new(clone_io_error(err)));
    }

    /// Return the terminal writer-task failure, if the task exited with an error.
    fn terminal_failure(&self) -> Option<IoError> {
        let guard = self
            .terminal_failure
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        guard.as_ref().map(|err| clone_io_error(err.as_ref()))
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    fn advance_generation(&self) -> u64 {
        let next = next_writer_generation();
        self.generation.store(next, Ordering::Release);
        next
    }
}

fn clone_io_error(err: &IoError) -> IoError {
    IoError::new(err.kind(), err.to_string())
}

impl RolloutRecorderParams {
    pub fn new(
        conversation_id: ThreadId,
        forked_from_id: Option<ThreadId>,
        source: SessionSource,
        thread_source: Option<ThreadSource>,
        root_thread_mode: Option<protocol::protocol::RootThreadMode>,
        root_agent_role: Option<String>,
        root_agent_path: Option<String>,
        base_instructions: BaseInstructions,
        dynamic_tools: Vec<DynamicToolSpec>,
    ) -> Self {
        Self::Create {
            conversation_id,
            forked_from_id,
            source,
            thread_source,
            root_thread_mode,
            root_agent_role,
            root_agent_path,
            base_instructions,
            dynamic_tools,
        }
    }

    pub fn resume(path: PathBuf) -> Self {
        Self::Resume { path }
    }
}

#[derive(Clone, Copy)]
enum ThreadListArchiveFilter {
    Active,
    Archived,
}

#[derive(Clone, Copy)]
enum ThreadListRepairMode {
    ScanAndRepair,
    StateDbOnly,
}

impl RolloutRecorder {
    /// List threads (rollout files) under the provided Codex home directory.
    #[allow(clippy::too_many_arguments)]
    pub async fn list_threads(
        state_db_ctx: Option<StateDbHandle>,
        config: &impl RolloutConfigView,
        page_size: usize,
        cursor: Option<&Cursor>,
        sort_key: ThreadSortKey,
        sort_direction: SortDirection,
        allowed_sources: &[SessionSource],
        model_providers: Option<&[String]>,
        cwd_filters: Option<&[PathBuf]>,
        default_provider: &str,
        search_term: Option<&str>,
    ) -> std::io::Result<ThreadsPage> {
        Self::list_threads_with_db_fallback(
            state_db_ctx,
            config,
            page_size,
            cursor,
            sort_key,
            sort_direction,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
            ThreadListArchiveFilter::Active,
            ThreadListRepairMode::ScanAndRepair,
            search_term,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn list_threads_from_state_db(
        state_db_ctx: Option<StateDbHandle>,
        config: &impl RolloutConfigView,
        page_size: usize,
        cursor: Option<&Cursor>,
        sort_key: ThreadSortKey,
        sort_direction: SortDirection,
        allowed_sources: &[SessionSource],
        model_providers: Option<&[String]>,
        cwd_filters: Option<&[PathBuf]>,
        default_provider: &str,
        search_term: Option<&str>,
    ) -> std::io::Result<ThreadsPage> {
        Self::list_threads_with_db_fallback(
            state_db_ctx,
            config,
            page_size,
            cursor,
            sort_key,
            sort_direction,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
            ThreadListArchiveFilter::Active,
            ThreadListRepairMode::StateDbOnly,
            search_term,
        )
        .await
    }

    /// List archived threads (rollout files) under the archived sessions directory.
    #[allow(clippy::too_many_arguments)]
    pub async fn list_archived_threads(
        state_db_ctx: Option<StateDbHandle>,
        config: &impl RolloutConfigView,
        page_size: usize,
        cursor: Option<&Cursor>,
        sort_key: ThreadSortKey,
        sort_direction: SortDirection,
        allowed_sources: &[SessionSource],
        model_providers: Option<&[String]>,
        cwd_filters: Option<&[PathBuf]>,
        default_provider: &str,
        search_term: Option<&str>,
    ) -> std::io::Result<ThreadsPage> {
        Self::list_threads_with_db_fallback(
            state_db_ctx,
            config,
            page_size,
            cursor,
            sort_key,
            sort_direction,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
            ThreadListArchiveFilter::Archived,
            ThreadListRepairMode::ScanAndRepair,
            search_term,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    pub async fn list_archived_threads_from_state_db(
        state_db_ctx: Option<StateDbHandle>,
        config: &impl RolloutConfigView,
        page_size: usize,
        cursor: Option<&Cursor>,
        sort_key: ThreadSortKey,
        sort_direction: SortDirection,
        allowed_sources: &[SessionSource],
        model_providers: Option<&[String]>,
        cwd_filters: Option<&[PathBuf]>,
        default_provider: &str,
        search_term: Option<&str>,
    ) -> std::io::Result<ThreadsPage> {
        Self::list_threads_with_db_fallback(
            state_db_ctx,
            config,
            page_size,
            cursor,
            sort_key,
            sort_direction,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
            ThreadListArchiveFilter::Archived,
            ThreadListRepairMode::StateDbOnly,
            search_term,
        )
        .await
    }

    #[allow(clippy::too_many_arguments)]
    async fn list_threads_with_db_fallback(
        state_db_ctx: Option<StateDbHandle>,
        config: &impl RolloutConfigView,
        page_size: usize,
        cursor: Option<&Cursor>,
        sort_key: ThreadSortKey,
        sort_direction: SortDirection,
        allowed_sources: &[SessionSource],
        model_providers: Option<&[String]>,
        cwd_filters: Option<&[PathBuf]>,
        default_provider: &str,
        archive_filter: ThreadListArchiveFilter,
        repair_mode: ThreadListRepairMode,
        search_term: Option<&str>,
    ) -> std::io::Result<ThreadsPage> {
        let codex_home = config.codex_home();
        let archived = match archive_filter {
            ThreadListArchiveFilter::Active => false,
            ThreadListArchiveFilter::Archived => true,
        };
        if cwd_filters.is_some_and(<[std::path::PathBuf]>::is_empty) {
            return Ok(ThreadsPage::default());
        }

        if matches!(repair_mode, ThreadListRepairMode::StateDbOnly) {
            return Ok(state_db::list_threads_db(
                state_db_ctx.as_deref(),
                codex_home,
                page_size,
                cursor,
                sort_key,
                sort_direction,
                allowed_sources,
                model_providers,
                cwd_filters,
                archived,
                search_term,
                /*validate_rollout_paths*/ false,
            )
            .await
            .map(Into::into)
            .unwrap_or_default());
        }

        let listing_has_metadata_filters = !allowed_sources.is_empty()
            || model_providers.is_some()
            || cwd_filters.is_some()
            || search_term.is_some();
        // Filesystem-first listing intentionally overfetches so we can repair stale/missing
        // SQLite rows before returning the scan page for filtered listings or the DB page for
        // unfiltered listings.
        let fs_page = match sort_direction {
            SortDirection::Asc => {
                list_threads_from_files_asc(
                    codex_home,
                    page_size,
                    cursor,
                    sort_key,
                    allowed_sources,
                    model_providers,
                    cwd_filters,
                    default_provider,
                    archived,
                    search_term,
                )
                .await?
            }
            SortDirection::Desc => {
                list_threads_from_files_desc(
                    codex_home,
                    page_size.saturating_mul(2),
                    cursor,
                    sort_key,
                    allowed_sources,
                    model_providers,
                    cwd_filters,
                    default_provider,
                    archived,
                    search_term,
                )
                .await?
            }
        };

        if state_db_ctx.is_none() {
            // Keep legacy behavior when SQLite is unavailable: return filesystem results
            // at the requested page size.
            state::record_fallback(
                "list_threads",
                "db_unavailable",
                /*telemetry_override*/ None,
            );
            return Ok(page_from_filesystem_scan(
                fs_page,
                sort_direction,
                page_size,
                sort_key,
            ));
        }

        // For metadata-filtered listings the filesystem page is the page we return. Track those
        // IDs so the later DB page only triggers full reconciliation for DB-only hits.
        let fs_page_thread_ids = fs_page
            .items
            .iter()
            .filter_map(|item| item.thread_id)
            .collect::<HashSet<_>>();

        // Warm the DB by repairing every filesystem hit before querying SQLite. Source/provider/cwd
        // filters are already validated from rollout head metadata, so lightweight read-repair is
        // enough there. Search can depend on full title metadata, so keep full reconciliation.
        for item in &fs_page.items {
            if search_term.is_some() {
                state_db::reconcile_rollout(
                    state_db_ctx.as_deref(),
                    item.path.as_path(),
                    default_provider,
                    /*builder*/ None,
                    &[],
                    Some(archived),
                    /*new_thread_memory_mode*/ None,
                )
                .await;
            } else {
                state_db::read_repair_rollout_path(
                    state_db_ctx.as_deref(),
                    item.thread_id,
                    Some(archived),
                    item.path.as_path(),
                    Some(default_provider),
                )
                .await;
            }
        }

        let db_page = state_db::list_threads_db(
            state_db_ctx.as_deref(),
            codex_home,
            page_size,
            cursor,
            sort_key,
            sort_direction,
            allowed_sources,
            model_providers,
            cwd_filters,
            archived,
            search_term,
            /*validate_rollout_paths*/ true,
        )
        .await;
        if let Some(db_page) = db_page {
            if search_term.is_some() {
                // Search is DB-authoritative: titles live only in SQLite, so the
                // file-backed scan cannot pre-filter by title. Warm the DB by
                // repairing the scanned files, then return the SQLite page
                // (possibly empty) rather than the unfiltered filesystem scan.
                if !db_page.items.is_empty() || cursor.is_some() {
                    for item in &db_page.items {
                        state_db::reconcile_rollout(
                            state_db_ctx.as_deref(),
                            item.rollout_path.as_path(),
                            default_provider,
                            /*builder*/ None,
                            &[],
                            Some(archived),
                            /*new_thread_memory_mode*/ None,
                        )
                        .await;
                    }
                    if let Some(repaired_db_page) = state_db::list_threads_db(
                        state_db_ctx.as_deref(),
                        codex_home,
                        page_size,
                        cursor,
                        sort_key,
                        sort_direction,
                        allowed_sources,
                        model_providers,
                        cwd_filters,
                        archived,
                        search_term,
                        /*validate_rollout_paths*/ true,
                    )
                    .await
                    {
                        return Ok(repaired_db_page.into());
                    }
                }
                return Ok(db_page.into());
            }
            if listing_has_metadata_filters {
                for item in &db_page.items {
                    // Rows that also appeared in the filesystem page were just validated from the
                    // rollout head. Rows only found by SQLite may be stale filter matches, so fully
                    // reconcile those before returning the filesystem-backed page.
                    if fs_page_thread_ids.contains(&item.id) {
                        continue;
                    }
                    state_db::reconcile_rollout(
                        state_db_ctx.as_deref(),
                        item.rollout_path.as_path(),
                        default_provider,
                        /*builder*/ None,
                        &[],
                        Some(archived),
                        /*new_thread_memory_mode*/ None,
                    )
                    .await;
                }
                state::record_fallback(
                    "list_threads",
                    "metadata_filter",
                    /*telemetry_override*/ None,
                );
                let page = page_from_filesystem_scan(fs_page, sort_direction, page_size, sort_key);
                return Ok(fill_missing_thread_item_metadata_from_state_db(
                    state_db_ctx.as_deref(),
                    page,
                )
                .await);
            }
            return Ok(db_page.into());
        }
        if listing_has_metadata_filters {
            if search_term.is_some() {
                // Search is DB-authoritative. If the SQLite listing failed after
                // a warm-up, returning the unfiltered filesystem scan would show
                // non-matching threads, so return an empty page instead.
                state::record_fallback(
                    "list_threads",
                    "search_db_error",
                    /*telemetry_override*/ None,
                );
                return Ok(ThreadsPage::default());
            }
            let page = page_from_filesystem_scan(fs_page, sort_direction, page_size, sort_key);
            state::record_fallback("list_threads", "db_error", /*telemetry_override*/ None);
            return Ok(fill_missing_thread_item_metadata_from_state_db(
                state_db_ctx.as_deref(),
                page,
            )
            .await);
        }
        // If SQLite listing still fails, return the filesystem page rather than failing the list.
        tracing::error!("Falling back on rollout system");
        tracing::warn!("state db discrepancy during list_threads_with_db_fallback: falling_back");
        state::record_fallback("list_threads", "db_error", /*telemetry_override*/ None);
        Ok(page_from_filesystem_scan(
            fs_page,
            sort_direction,
            page_size,
            sort_key,
        ))
    }

    /// Attempt to create a new [`RolloutRecorder`].
    ///
    /// For newly created sessions, this precomputes path/metadata and defers
    /// file creation/open until an explicit `persist()` call.
    ///
    /// For resumed sessions, this immediately opens the existing rollout file.
    pub async fn new(
        config: &impl RolloutConfigView,
        params: RolloutRecorderParams,
    ) -> std::io::Result<Self> {
        let (file, deferred_log_file_info, rollout_path, meta, thread_id) = match params {
            RolloutRecorderParams::Create {
                conversation_id,
                forked_from_id,
                source,
                thread_source,
                root_thread_mode,
                root_agent_role,
                root_agent_path,
                base_instructions,
                dynamic_tools,
            } => {
                let log_file_info = precompute_log_file_info(
                    config,
                    conversation_id,
                    root_agent_role.as_deref(),
                    root_agent_path.as_deref(),
                )?;
                let path = log_file_info.path.clone();
                let session_id = log_file_info.conversation_id;
                let started_at = log_file_info.timestamp;

                let timestamp_format: &[FormatItem] = format_description!(
                    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
                );
                let timestamp = started_at
                    .to_offset(time::UtcOffset::UTC)
                    .format(timestamp_format)
                    .map_err(|e| IoError::other(format!("failed to format timestamp: {e}")))?;

                let session_meta = SessionMeta {
                    id: session_id,
                    forked_from_id,
                    timestamp,
                    cwd: config.cwd().to_path_buf(),
                    originator: originator().value,
                    cli_version: env!("CARGO_PKG_VERSION").to_string(),
                    agent_nickname: source.get_nickname(),
                    agent_role: root_agent_role.or_else(|| source.get_agent_role()),
                    source,
                    thread_source,
                    root_thread_mode,
                    model_provider: Some(config.model_provider_id().to_string()),
                    base_instructions: Some(base_instructions),
                    dynamic_tools: if dynamic_tools.is_empty() {
                        None
                    } else {
                        Some(dynamic_tools)
                    },
                    memory_mode: (!config.generate_memories()).then_some("disabled".to_string()),
                    subscriptions: None,
                };

                (
                    None,
                    Some(log_file_info),
                    path,
                    Some(session_meta),
                    session_id,
                )
            }
            RolloutRecorderParams::Resume { path } => {
                let head_path = resolve_current_segment_path(path.as_path())
                    .await
                    .unwrap_or(path);
                let thread_id = resume_thread_id(head_path.as_path()).await?;
                (
                    Some(
                        tokio::fs::OpenOptions::new()
                            .append(true)
                            .open(&head_path)
                            .await?,
                    ),
                    None,
                    head_path,
                    None,
                    thread_id,
                )
            }
        };

        // Clone the cwd for the spawned task to collect git info asynchronously
        let cwd = config.cwd().to_path_buf();

        // A reasonably-sized bounded channel. If the buffer fills up the send
        // future will yield, which is fine – we only need to ensure we do not
        // perform *blocking* I/O on the caller's thread.
        let (tx, rx) = mpsc::channel::<RolloutCmd>(256);
        // Spawn a Tokio task that owns the file handle and performs async
        // writes. Using `tokio::fs::File` keeps everything on the async I/O
        // driver instead of blocking the runtime.
        let writer_task = Arc::new(RolloutWriterTask::new());
        let writer_task_for_spawn = Arc::clone(&writer_task);
        let rollout_path_for_spawn = rollout_path.clone();
        let current_rollout_path = Arc::new(Mutex::new(rollout_path.clone()));
        let current_rollout_path_for_spawn = Arc::clone(&current_rollout_path);
        let segment_chain = SegmentChain::new(rollout_path, thread_id);
        let handle = tokio::task::spawn(async move {
            let result = rollout_writer(
                file,
                deferred_log_file_info,
                rx,
                meta,
                cwd,
                rollout_path_for_spawn.clone(),
                current_rollout_path_for_spawn,
                segment_chain,
                Arc::clone(&writer_task_for_spawn),
            )
            .await;
            if let Err(err) = result {
                // This is the terminal background-task failure path. Normal I/O failures stay inside
                // `rollout_writer`, are reported through command acks, and leave items buffered for retry.
                error!(
                    "rollout writer task failed for {}: {err}",
                    rollout_path_for_spawn.display()
                );
                writer_task_for_spawn.mark_failed(&err);
            }
        });
        writer_task.set_handle(handle);

        Ok(Self {
            tx,
            writer_task,
            current_rollout_path,
        })
    }

    pub fn rollout_path(&self) -> PathBuf {
        self.current_rollout_path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// Generation of the current open segment, or `None` if the writer task
    /// has reached a terminal failure. A caller that compares this token before
    /// and after an incremental scan can prove the same writer open cycle
    /// produced the appended bytes under the live rollout append-only contract.
    /// It does not detect an external in-place truncate or rewrite.
    pub fn writer_generation(&self) -> Option<u64> {
        if self.writer_task.terminal_failure().is_some() {
            return None;
        }
        Some(self.writer_task.generation())
    }

    pub async fn record_canonical_items(&self, items: Vec<RolloutItem>) -> std::io::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        self.tx
            .send(RolloutCmd::AddItems(items))
            .await
            .map_err(|e| {
                self.writer_task.terminal_failure().unwrap_or_else(|| {
                    IoError::other(format!("failed to queue rollout items: {e}"))
                })
            })
    }

    /// Provide a pre-collected git snapshot to write in the first `session_meta`
    /// line, so the recorder does not collect git itself on first append.
    ///
    /// `git` is `Some` when the caller collected git, and `None` when the caller
    /// already determined the cwd is not a git repository (no git to write).
    /// Callers that never invoke this keep the legacy behavior: the recorder
    /// collects git on the first `session_meta` write.
    ///
    /// This only queues the snapshot; it does not materialize the rollout. The
    /// `session_meta` line is still written lazily on the first persist/flush.
    pub async fn set_initial_git(&self, git: Option<ProtocolGitInfo>) -> std::io::Result<()> {
        self.tx
            .send(RolloutCmd::SetInitialGit(git))
            .await
            .map_err(|e| {
                self.writer_task.terminal_failure().unwrap_or_else(|| {
                    IoError::other(format!("failed to queue rollout initial git: {e}"))
                })
            })
    }

    /// Materialize the rollout file and persist all buffered items.
    ///
    /// This is idempotent. If materialization fails, the recorder keeps all pending items in memory
    /// and a later `persist()` or `flush()` can retry opening and writing the rollout file.
    pub async fn persist(&self) -> std::io::Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(RolloutCmd::Persist { ack: tx })
            .await
            .map_err(|e| {
                self.writer_task.terminal_failure().unwrap_or_else(|| {
                    IoError::other(format!("failed to queue rollout persist: {e}"))
                })
            })?;
        rx.await.map_err(|e| {
            self.writer_task.terminal_failure().unwrap_or_else(|| {
                IoError::other(format!("failed waiting for rollout persist: {e}"))
            })
        })?
    }

    /// Flush all queued writes and wait until they are committed by the writer task.
    ///
    /// If the first writer attempt fails, the writer drops and reopens the file handle before
    /// retrying. This returns an error only when that retry also fails or the writer task is gone.
    pub async fn flush(&self) -> std::io::Result<()> {
        let (tx, rx) = oneshot::channel();
        self.tx
            .send(RolloutCmd::Flush { ack: tx })
            .await
            .map_err(|e| {
                self.writer_task.terminal_failure().unwrap_or_else(|| {
                    IoError::other(format!("failed to queue rollout flush: {e}"))
                })
            })?;
        rx.await.map_err(|e| {
            self.writer_task
                .terminal_failure()
                .unwrap_or_else(|| IoError::other(format!("failed waiting for rollout flush: {e}")))
        })?
    }

    pub async fn load_rollout_items(
        path: &Path,
    ) -> std::io::Result<(Vec<RolloutItem>, Option<ThreadId>, usize)> {
        let snapshot = Self::load_rollout_snapshot(path).await?;
        Ok((snapshot.items, snapshot.thread_id, snapshot.parse_errors))
    }

    /// Fully read and validate a segment as usual, but let a caller retain only
    /// its operation-local result instead of every typed history item.
    ///
    /// Unlike [`Self::load_rollout_snapshot`], this does not drop retired item
    /// types (`TurnItem::Skipped`); the `fold` callback sees them. Callers that
    /// would be confused by them must filter, as the restart-history selector
    /// does.
    #[cfg(any(test, feature = "test-support"))]
    pub async fn fold_rollout_items<S>(
        path: &Path,
        mut state: S,
        mut fold: impl FnMut(&mut S, RolloutItem),
    ) -> std::io::Result<S> {
        let text = read_fold_segment(path).await?;
        let mut accepted_count = 0usize;
        let mut parse_errors = 0usize;
        let mut thread_id = None;
        for line in text.lines() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parsed = match parse_rollout_line_before_legacy_filter(trimmed) {
                Ok(parsed) => parsed,
                Err(e) => {
                    warn!("failed to parse line as JSON: {line:?}, error: {e}");
                    parse_errors = parse_errors.saturating_add(1);
                    continue;
                }
            };
            match parsed.after_legacy_filter() {
                Some(Ok(line)) => {
                    if thread_id.is_none()
                        && let RolloutItem::SessionMeta(meta) = &line.item
                    {
                        thread_id = Some(meta.meta.id);
                    }
                    accepted_count += 1;
                    fold(&mut state, line.item);
                }
                Some(Err(e)) => {
                    trace!("failed to parse rollout line: {e}");
                    parse_errors = parse_errors.saturating_add(1);
                }
                None => {}
            }
        }
        tracing::debug!(
            "Resumed rollout with {} items, thread ID: {:?}, parse errors: {}",
            accepted_count, thread_id, parse_errors,
        );
        Ok(state)
    }

    /// Read one complete segment for prepared-context recovery, retaining only
    /// injected-context completion events and compaction boundaries. Lines whose
    /// envelope type is neither `event_msg` nor `compacted` are skipped without
    /// parsing; retained lines are fully parsed without building their typed
    /// history. Callers retain responsibility for lineage order and canonical
    /// validation.
    pub async fn fold_prepared_recovery_items<S>(
        path: &Path,
        state: S,
        fold: impl FnMut(&mut S, RolloutItem),
    ) -> std::io::Result<S> {
        Self::fold_selected_rollout_items(
            path,
            state,
            &["event_msg", "compacted"],
            None,
            is_prepared_recovery_item,
            fold,
        )
        .await
    }

    pub async fn latest_subscriptions(
        path: &Path,
    ) -> std::io::Result<Option<Vec<protocol::subscriptions::PersistedSubscription>>> {
        Self::fold_selected_rollout_items(
            path,
            None,
            &["session_meta"],
            None,
            |item| matches!(item, RolloutItem::SessionMeta(_)),
            |latest, item| observe_latest_subscriptions(latest, &item),
        )
        .await
    }

    /// Read one segment keeping only events needed to rebuild runtime-restart
    /// history and the latest durable run config. Lines whose envelope type is
    /// not `event_msg` are skipped without parsing; retained lines are fully
    /// parsed without building their typed history. The returned items preserve
    /// file order.
    pub async fn load_restart_history_items(path: &Path) -> std::io::Result<Vec<RolloutItem>> {
        let chunk = Self::load_restart_history_items_from(path, 0).await?;
        let mut items = chunk.complete_items;
        items.extend(chunk.tail_items);
        Ok(items)
    }

    /// Scan restart-history items from `start_offset` while keeping the last
    /// complete-line offset and any unterminated tail separate.
    ///
    /// This shares the exact prefilter/parse/legacy-filter path used by
    /// [`Self::load_restart_history_items`]. Callers that cache a projection can
    /// therefore append only newly completed lines and reparse the pending tail
    /// on the next read without re-reading the segment prefix. That reuse is
    /// valid only while the live segment remains append-only; callers must use
    /// a full rescan after an external truncate or rewrite.
    pub async fn load_restart_history_items_from(
        path: &Path,
        start_offset: u64,
    ) -> std::io::Result<RestartHistoryChunk> {
        let path = resolve_fold_path(path).await?;
        Self::read_restart_history_chunk(path.as_path(), start_offset).await
    }

    /// Return the bytes immediately preceding `end_offset` when the file is
    /// large enough. Used by incremental cache callers to prove that the
    /// committed prefix still ends at the same boundary without rereading it.
    pub async fn restart_history_boundary_bytes(
        path: &Path,
        end_offset: u64,
        max_len: usize,
    ) -> std::io::Result<Vec<u8>> {
        let path = if path.is_dir() {
            resolve_current_segment_path(path).await?
        } else {
            path.to_path_buf()
        };
        let mut file = tokio::fs::File::open(path).await?;
        let file_len = file.metadata().await?.len();
        if end_offset > file_len {
            return Err(IoError::new(
                std::io::ErrorKind::UnexpectedEof,
                format!(
                    "restart history boundary offset {end_offset} exceeds file length {file_len}"
                ),
            ));
        }
        let read_len = end_offset.min(max_len as u64);
        let start_offset = end_offset - read_len;
        if start_offset > 0 {
            file.seek(std::io::SeekFrom::Start(start_offset)).await?;
        }
        let mut bytes = vec![0; read_len as usize];
        file.read_exact(&mut bytes).await?;
        Ok(bytes)
    }

    async fn read_restart_history_chunk(
        path: &Path,
        start_offset: u64,
    ) -> std::io::Result<RestartHistoryChunk> {
        let mut file = tokio::fs::File::open(path).await?;
        let file_len = file.metadata().await?.len();
        if start_offset > file_len {
            return Err(IoError::new(
                std::io::ErrorKind::UnexpectedEof,
                format!(
                    "restart history start offset {start_offset} exceeds file length {file_len}"
                ),
            ));
        }
        if start_offset > 0 {
            file.seek(std::io::SeekFrom::Start(start_offset)).await?;
        }
        let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
        let mut line = Vec::new();
        let mut saw_nonempty = false;
        let mut chunk = RestartHistoryChunk {
            consumed_offset: start_offset,
            ..RestartHistoryChunk::default()
        };
        let mut cursor = start_offset;
        loop {
            line.clear();
            let read = reader.read_until(b'\n', &mut line).await?;
            if read == 0 {
                break;
            }
            cursor = cursor.saturating_add(read as u64);
            let complete = line.last() == Some(&b'\n');
            if complete {
                let text = std::str::from_utf8(&line).map_err(|err| {
                    IoError::new(std::io::ErrorKind::InvalidData, err)
                })?;
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    chunk.consumed_offset = cursor;
                    continue;
                }
                saw_nonempty = true;
                if let Some(item) = select_rollout_line(
                    trimmed,
                    &["event_msg"],
                    Some(&is_restart_history_event_type),
                    &is_restart_history_item,
                ) {
                    chunk.complete_items.push(item);
                }
                chunk.consumed_offset = cursor;
            } else {
                chunk.has_unterminated_tail = true;
                let text = std::str::from_utf8(&line).map_err(|err| {
                    IoError::new(std::io::ErrorKind::InvalidData, err)
                })?;
                let trimmed = text.trim();
                if !trimmed.is_empty() {
                    saw_nonempty = true;
                    if let Some(item) = select_rollout_line(
                        trimmed,
                        &["event_msg"],
                        Some(&is_restart_history_event_type),
                        &is_restart_history_item,
                    ) {
                        chunk.tail_items.push(item);
                    }
                }
                break;
            }
        }
        let final_len = reader.get_ref().metadata().await?.len();
        if final_len < file_len || cursor > final_len {
            return Err(IoError::new(
                std::io::ErrorKind::UnexpectedEof,
                format!(
                    "restart history segment changed during scan: read cursor {cursor}, file length {file_len} -> {final_len}"
                ),
            ));
        }
        chunk.file_len = final_len;
        if start_offset == 0 && !saw_nonempty {
            return Err(IoError::other("empty session file"));
        }
        Ok(chunk)
    }

    /// Test-only helper: the production status projection no longer reads the
    /// rollout tail, so this stays gated to keep the dead API out of builds.
    ///
    /// Return the last event that maps to an agent status (`None` if the
    /// rollout has none).
    ///
    /// Scans backwards from EOF and stops at the first status-bearing line, so
    /// a rollout whose last status event sits near EOF costs a few blocks, not
    /// a full read. Non-`event_msg` lines and `event_msg` lines that cannot
    /// carry a status are skipped by the cheap pre-filter. Semantics match a
    /// full scan: the returned item is the last status-bearing event in file
    /// order.
    #[cfg(test)]
    pub async fn load_last_agent_status_event(path: &Path) -> std::io::Result<Option<RolloutItem>> {
        Self::load_last_item_from_tail(path, 0, false, &is_agent_status_item)
            .await
            .map(|(item, _parse_errors)| item)
    }

    async fn fold_selected_rollout_items<S>(
        path: &Path,
        mut state: S,
        // The only envelope types that can be selected. A line that spells none
        // of these names cannot parse to a selectable envelope, so it is skipped
        // before the JSON parse. Escapes are handled by also keeping any line
        // that contains `\u`; see the prefilter below. This single list drives
        // both the prefilter and the type check, so the two cannot disagree.
        selectable_types: &[&str],
        select_payload_type: Option<&(dyn Fn(&str) -> bool + Sync)>,
        select_item: impl Fn(&RolloutItem) -> bool,
        mut fold: impl FnMut(&mut S, RolloutItem),
    ) -> std::io::Result<S> {
        // Stream lines instead of retaining the whole segment as one string: a
        // large rollout is tens to hundreds of megabytes, and these projections
        // keep only a small slice of it. Selected items are buffered and folded
        // only after the whole segment reads successfully, so a read or UTF-8
        // failure still fires no callback (the previous `read_to_string`
        // contract). The buffered items are moved into `state`, never cloned.
        let path = resolve_fold_path(path).await?;
        let mut selected = Vec::new();
        Self::for_each_rollout_line(path.as_path(), |trimmed| {
            if let Some(item) = select_rollout_line(
                trimmed,
                selectable_types,
                select_payload_type,
                &select_item,
            ) {
                selected.push(item);
            }
        })
        .await?;
        for item in selected {
            fold(&mut state, item);
        }
        Ok(state)
    }

    pub async fn load_rollout_snapshot(path: &Path) -> std::io::Result<RolloutSnapshot> {
        Self::load_rollout_snapshot_inner(path).await
    }

    /// Keep the normal metadata summary and the first session cwd. When
    /// `include_latest_run_config` is set, also keep the latest run config
    /// event in the file. These items are not sufficient for replay.
    ///
    /// Callers that only need identity/summary facts (the warm `turn/start`
    /// path) pass `false` and pay no backward tail scan at all. Callers that
    /// return the durable run config (`thread/read`) pass `true`.
    ///
    /// `false` only drops run configs that live past the head. A run config the
    /// head happened to collect before the summary was satisfied may still be
    /// retained, depending on where the head loop stopped.
    pub async fn load_loaded_resume_snapshot(
        path: &Path,
        include_latest_run_config: bool,
    ) -> std::io::Result<RolloutSnapshot> {
        Self::load_loaded_resume_snapshot_inner(path, include_latest_run_config).await
    }

    /// Loaded-resume projection over a head prefix, plus an optional backward
    /// tail scan.
    ///
    /// The projection retains only the leading identity/summary items and the
    /// last `thread_run_config_updated` event, so the middle of a large rollout
    /// can never contribute. The head is read until the summary is satisfied.
    /// When `include_latest_run_config` is set, the tail is then scanned
    /// backwards from EOF and stops at the first run config. A large rollout is
    /// dominated by `turn_context` payloads that are discarded anyway, so
    /// stopping before the middle is the win. A rollout whose last run config
    /// is near EOF pays a few blocks; one with no run config pays a single
    /// backward pass over the tail — never a re-read.
    ///
    /// With `include_latest_run_config` unset the tail scan is skipped
    /// entirely, so a run config that lives past the head is not returned. A
    /// run config collected by the head loop is still kept, so the result may
    /// carry a run config that is not the newest one in the file.
    ///
    /// `parse_errors` counts malformed lines in the head and in the tail region
    /// actually scanned. A malformed line in the unread middle is not counted,
    /// because that region is never parsed; the previous full scan counted it.
    /// For the same reason, invalid UTF-8 in the unread middle no longer fails
    /// this projection, though it still fails the full scan. Both differences
    /// are intentional: reading the middle would undo the whole speedup.
    async fn load_loaded_resume_snapshot_inner(
        path: &Path,
        include_latest_run_config: bool,
    ) -> std::io::Result<RolloutSnapshot> {
        let path = if path.is_dir() {
            resolve_current_segment_path(path).await?
        } else {
            path.to_path_buf()
        };
        let path = path.as_path();
        trace!("Resuming rollout from {path:?} (loaded resume snapshot)");

        let mut items: Vec<RolloutItem> = Vec::new();
        let mut thread_id: Option<ThreadId> = None;
        let mut parse_errors = 0usize;
        let mut summary = HeadSummaryAccumulator::default();
        let mut leading_significant_seen = false;
        let mut session_meta_line = None;
        let mut last_run_config: Option<RolloutItem> = None;
        #[cfg(test)]
        let mut counters = RolloutParseCounters::default();

        // Head: consume lines until the summary has everything it needs. This
        // also yields the first session meta and thread id.
        let mut head_end: Option<u64> = None;
        let mut bytes_read = 0u64;
        let mut nonempty_lines = 0usize;
        let mut reader =
            tokio::io::BufReader::with_capacity(64 * 1024, tokio::fs::File::open(path).await?);
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line).await?;
            if read == 0 {
                break;
            }
            bytes_read += read as u64;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            nonempty_lines += 1;
            // `turn_context` and `compacted` lines, and known events other than
            // the two preview sources or the retained run config, cannot change
            // this projection's head output. `observe_opaque_line` keeps
            // `lines_scanned` identical, so skipping the decode only avoids
            // lexing payloads that are discarded anyway. Non-canonical lines
            // and unknown events still fall through to the typed parser.
            if resume_head_line_is_inert(trimmed) {
                summary.observe_opaque_line();
                #[cfg(test)]
                {
                    counters.inert_head_skips += 1;
                }
                // Mirror the post-parse break exactly: the typed path would
                // reach the same check after an inert line, so stopping here
                // keeps `head_end` (and therefore the tail scan start and
                // `parse_errors` accounting) byte-for-byte identical.
                if !summary.wants_more() && leading_significant_seen && thread_id.is_some() {
                    head_end = Some(bytes_read);
                    break;
                }
                continue;
            }
            let parsed = match parse_rollout_line_before_legacy_filter(trimmed) {
                Ok(parsed) => parsed,
                Err(e) => {
                    summary.observe_nonempty_line(None);
                    warn!("failed to parse line as JSON: {trimmed:?}, error: {e}");
                    parse_errors = parse_errors.saturating_add(1);
                    if !summary.wants_more() && leading_significant_seen && thread_id.is_some() {
                        head_end = Some(bytes_read);
                        break;
                    }
                    continue;
                }
            };
            summary.observe_nonempty_line(parsed.line.as_ref().ok());
            if !leading_significant_seen {
                match parsed.line.as_ref().ok().map(|line| &line.item) {
                    Some(RolloutItem::SessionMeta(meta_line)) => {
                        leading_significant_seen = true;
                        session_meta_line = Some(meta_line.clone());
                    }
                    Some(RolloutItem::ResponseItem(_)) => {
                        leading_significant_seen = true;
                    }
                    Some(
                        RolloutItem::Compacted(_)
                        | RolloutItem::TurnContext(_)
                        | RolloutItem::EventMsg(_),
                    )
                    | None => {}
                }
            }
            let Some(rollout_line) = parsed.after_legacy_filter() else {
                continue;
            };
            match rollout_line {
                Ok(line) => match line.item {
                    RolloutItem::SessionMeta(meta) if thread_id.is_none() => {
                        thread_id = Some(meta.meta.id);
                        items.push(RolloutItem::SessionMeta(meta));
                    }
                    item @ RolloutItem::EventMsg(
                        protocol::protocol::EventMsg::ThreadRunConfigUpdated(_),
                    ) => {
                        // A run config inside the head is still "latest so far";
                        // the tail scan below overwrites it if a later one exists.
                        last_run_config = Some(item);
                    }
                    _ => {}
                },
                Err(_) => parse_errors = parse_errors.saturating_add(1),
            }
            if !summary.wants_more() && leading_significant_seen && thread_id.is_some() {
                head_end = Some(bytes_read);
                break;
            }
        }
        drop(reader);

        if nonempty_lines == 0 {
            return Err(IoError::other("empty session file"));
        }

        // Tail: find the last run config after the head. A run config in the
        // tail supersedes any head one, matching the full scan's last-wins.
        // Callers that never read the run config skip this pass entirely; the
        // head already collected any run config it happened to contain.
        if include_latest_run_config
            && let Some(head_end) = head_end
        {
            let (tail_run_config, tail_parse_errors) =
                Self::load_last_run_config_from_tail(path, head_end).await?;
            parse_errors = parse_errors.saturating_add(tail_parse_errors);
            if let Some(tail_run_config) = tail_run_config {
                last_run_config = Some(tail_run_config);
            }
        }
        items.extend(last_run_config);

        tracing::debug!(
            "Resumed rollout with {} items, thread ID: {:?}, parse errors: {}",
            items.len(),
            thread_id,
            parse_errors,
        );
        let thread_item = summary.into_thread_item(path.to_path_buf(), /*updated_at*/ None);
        Ok(RolloutSnapshot {
            items,
            thread_id,
            parse_errors,
            thread_item,
            session_meta_line,
            #[cfg(test)]
            parse_counters: counters,
        })
    }

    /// Scan backwards from EOF for the last `thread_run_config_updated` line.
    ///
    /// Only bytes at or after `skip_before` are read, so the head the caller
    /// already parsed is never read twice. The scan walks fixed-size blocks
    /// backwards and reconstructs every line exactly once: the leading fragment
    /// of a block is carried into the next (earlier) block, so a line split
    /// across a block boundary is still parsed whole. Walking backwards means
    /// the first run config found is the last one in file order, which is the
    /// only one the projection keeps.
    ///
    /// This is a single pass over the scanned region: a rollout whose last run
    /// config sits near EOF stops after a few blocks, and a rollout with no run
    /// config costs one full read of the tail — the same work as the previous
    /// full scan minus the head, never a re-read. The typed item is returned so
    /// last-key and legacy-filter semantics stay identical to the full path.
    async fn load_last_run_config_from_tail(
        path: &Path,
        skip_before: u64,
    ) -> std::io::Result<(Option<RolloutItem>, usize)> {
        Self::load_last_item_from_tail(path, skip_before, true, &|item: &RolloutItem| {
            matches!(
                item,
                RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadRunConfigUpdated(_))
            )
        })
        .await
    }

    /// Scan backwards from EOF for the last line whose parsed item satisfies
    /// `select`, stopping as soon as one is found.
    ///
    /// Only bytes at or after `skip_before` are read. The scan walks
    /// fixed-size blocks backwards and reconstructs every line exactly once:
    /// the leading fragment of a block is carried into the next (earlier)
    /// block, so a line split across a block boundary is still parsed whole.
    /// Walking backwards means the first matching line found is the last one in
    /// file order.
    ///
    /// This is a single pass over the scanned region: an item near EOF stops
    /// after a few blocks, and a rollout with no match costs one full read of
    /// the tail. The typed item is returned so last-key and legacy-filter
    /// semantics stay identical to the full path.
    async fn load_last_item_from_tail(
        path: &Path,
        skip_before: u64,
        // When true, apply the loaded-resume fast skip that drops every
        // `event_msg` except `thread_run_config_updated`. The run-config scan
        // wants that; the agent-status scan must parse all `event_msg` lines.
        skip_non_config_event_msg: bool,
        select: &(dyn Fn(&RolloutItem) -> bool + Sync),
    ) -> std::io::Result<(Option<RolloutItem>, usize)> {
        // The block size grows geometrically from a small first read so an
        // item near EOF (the common case: the last status/run-config event is
        // usually the final line) costs a few hundred KiB, not a full 8 MiB.
        // Block boundaries are irrelevant to correctness: the carry logic
        // reconstructs any line split across a boundary, so the parsed lines —
        // and their order — are identical to a single-block scan.
        const FIRST_BLOCK: u64 = 256 * 1024;
        const MAX_BLOCK: u64 = 8 * 1024 * 1024;
        let mut file = tokio::fs::File::open(path).await?;
        let len = file.metadata().await?.len();
        let mut parse_errors = 0usize;
        if len <= skip_before {
            return Ok((None, parse_errors));
        }
        let mut found = None;
        let mut pos = len;
        // Right-hand fragment of a line whose beginning lies in an earlier,
        // not-yet-read block. Appended *after* each block (`buf = block ++
        // carry`) so the split line becomes contiguous and is parsed whole.
        let mut carry: Vec<u8> = Vec::new();
        let mut buf: Vec<u8> = Vec::new();
        let mut block: u64 = FIRST_BLOCK;
        'blocks: while pos > skip_before {
            let block_start = pos.saturating_sub(block).max(skip_before);
            // `skip_before` is a line boundary (the head ended after a complete
            // line), so the first fragment of the earliest block is complete.
            let region_starts_here = block_start == skip_before;
            file.seek(std::io::SeekFrom::Start(block_start)).await?;
            // `carry` holds the right-hand fragment of a line whose head is in
            // an earlier block, so it belongs *after* the block: the combined
            // `buf` is the earlier block followed by that fragment, which makes
            // the split line contiguous and parseable. Reserving up front keeps
            // the append from reallocating the whole block.
            let block_len = (pos - block_start) as usize;
            buf.clear();
            buf.reserve(carry.len().saturating_add(block_len));
            buf.resize(block_len, 0);
            file.read_exact(&mut buf[..]).await?;
            buf.extend_from_slice(&carry);
            carry.clear();
            // `buf` ends at a line boundary: EOF for the last block, or the
            // newline that terminated the carried fragment for an earlier one.
            // Its first line is complete only when this block starts at
            // `skip_before`; otherwise that leading fragment began in an
            // earlier block and is carried forward instead of parsed here.
            let lo = if region_starts_here {
                0
            } else {
                match memchr::memchr(b'\n', &buf) {
                    Some(first_newline) => {
                        carry.extend_from_slice(&buf[..first_newline]);
                        first_newline + 1
                    }
                    None => {
                        carry.extend_from_slice(&buf);
                        buf.len()
                    }
                }
            };
            let mut end = buf.len();
            while end > lo {
                let line_start = match memchr::memrchr(b'\n', &buf[lo..end]) {
                    Some(newline) => lo + newline + 1,
                    None => lo,
                };
                let segment = &buf[line_start..end];
                // Point `end` at the newline that precedes this line (or below
                // `lo` for the first line) so the next `memrchr` skips it and
                // the `while end > lo` test ends the loop. Do not "fix" this to
                // `end = line_start`.
                end = line_start.saturating_sub(1);
                let text = std::str::from_utf8(segment)
                    .map_err(|err| IoError::other(format!("invalid UTF-8 in rollout: {err}")))?;
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    continue;
                }
                // Same classification as the full scan: provably harmless lines
                // are skipped without parsing, everything else keeps the typed
                // parser's error accounting.
                if (skip_non_config_event_msg && is_skippable_loaded_resume_item(trimmed))
                    || is_skippable_by_envelope(trimmed)
                {
                    continue;
                }
                let Ok(parsed) = parse_rollout_line_before_legacy_filter(trimmed) else {
                    parse_errors = parse_errors.saturating_add(1);
                    continue;
                };
                match parsed.after_legacy_filter() {
                    Some(Ok(rollout_line)) => {
                        if select(&rollout_line.item) {
                            found = Some(rollout_line.item);
                            break 'blocks;
                        }
                    }
                    Some(Err(_)) => parse_errors = parse_errors.saturating_add(1),
                    None => {}
                }
            }
            pos = block_start;
            block = (block * 2).min(MAX_BLOCK);
        }
        Ok((found, parse_errors))
    }

    /// Visit non-empty rollout lines without retaining the complete file text.
    ///
    /// Full-session resumes still build the complete item list; the point of
    /// streaming here is to avoid holding both the raw JSONL text and the
    /// parsed representation at the same time.
    async fn for_each_rollout_line(
        path: &Path,
        mut visit: impl FnMut(&str),
    ) -> std::io::Result<()> {
        let file = tokio::fs::File::open(path).await?;
        let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
        let mut line = String::new();
        let mut saw_nonempty = false;
        loop {
            line.clear();
            if reader.read_line(&mut line).await? == 0 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            saw_nonempty = true;
            visit(trimmed);
        }
        if !saw_nonempty {
            return Err(IoError::other("empty session file"));
        }
        Ok(())
    }

    /// Blocking twin of [`Self::for_each_rollout_line`].
    ///
    /// Used by the full snapshot parse, which runs on the blocking pool: a
    /// blocking thread cannot `.await`, so the file is read with the sync
    /// `BufReader`. Line splitting, blank-line skipping, the `"empty session
    /// file"` error and the invalid-UTF-8 `InvalidData` failure are identical to
    /// the async version, so the parsed result is byte-for-byte the same.
    fn for_each_rollout_line_blocking(
        path: &Path,
        mut visit: impl FnMut(&str),
    ) -> std::io::Result<()> {
        let file = File::open(path)?;
        let mut reader = std::io::BufReader::with_capacity(64 * 1024, file);
        let mut line = String::new();
        let mut saw_nonempty = false;
        loop {
            line.clear();
            if reader.read_line(&mut line)? == 0 {
                break;
            }
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            saw_nonempty = true;
            visit(trimmed);
        }
        if !saw_nonempty {
            return Err(IoError::other("empty session file"));
        }
        Ok(())
    }

    async fn load_rollout_snapshot_inner(path: &Path) -> std::io::Result<RolloutSnapshot> {
        let path = if path.is_dir() {
            resolve_current_segment_path(path).await?
        } else {
            path.to_path_buf()
        };
        // The parse below is pure synchronous CPU over the whole segment — for a
        // large rollout hundreds of milliseconds of JSON decoding. Run it on the
        // blocking pool so it cannot occupy a tokio worker that concurrently
        // serves other connections' read snapshots. The segment path is resolved
        // above, before the offload, so this keeps the async directory handling.
        // The byte-shortcut kill switch is a thread-local read by the parse, so
        // read it here on the caller's thread and hand the value to the offload.
        let byte_shrink_disabled = byte_shrink_disabled();
        // The parse logs `Resuming rollout from …`, which callers key on to
        // count rollout reads per RPC trace. A blocking-pool thread starts with
        // no span context, so carry the caller's span across the offload or
        // those events would detach from the request that caused them.
        let span = tracing::Span::current();
        let join = tokio::task::spawn_blocking(move || {
            span.in_scope(|| Self::load_rollout_snapshot_blocking(&path, byte_shrink_disabled))
        });
        match join.await {
            Ok(result) => result,
            Err(err) if err.is_panic() => std::panic::resume_unwind(err.into_panic()),
            Err(err) => {
                // `spawn_blocking` only fails by panic or cancellation; a
                // cancelled parse cannot be reconstructed, so surface it as a
                // panic-like abort instead of inventing an empty snapshot.
                panic!("rollout snapshot parse task was cancelled: {err}");
            }
        }
    }

    /// Synchronous full-segment parse. Runs on the blocking pool; see
    /// [`Self::load_rollout_snapshot_inner`].
    fn load_rollout_snapshot_blocking(
        path: &Path,
        byte_shrink_disabled: bool,
    ) -> std::io::Result<RolloutSnapshot> {
        trace!("Resuming rollout from {path:?} (full snapshot)");

        let mut items: Vec<RolloutItem> = Vec::new();
        let mut thread_id: Option<ThreadId> = None;
        let mut parse_errors = 0usize;
        let mut summary = HeadSummaryAccumulator::default();
        let mut leading_significant_seen = false;
        let mut session_meta_line = None;
        #[cfg(test)]
        let mut counters = RolloutParseCounters::default();
        // Shrink repeated `init_context_snapshot` payloads as we parse, so the
        // peak allocation is one full snapshot per distinct content run instead
        // of one per turn. See `TurnContextDedupState` for the equivalence
        // argument.
        let mut turn_context_dedup = TurnContextDedupState::default();
        Self::for_each_rollout_line_blocking(path, |trimmed| {
            // Fast path: a `turn_context` line whose identity fields and both
            // raw `sections` payloads match the current baseline is shrunk
            // straight from borrowed JSON, so the ~1MB payload is never
            // materialised. This must run before the full parse below: that
            // parse is the cost this change exists to remove.
            //
            // `observe_nonempty_line(None)` is equivalent to passing the parsed
            // line here: for `TurnContext` the accumulator only bumps
            // `lines_scanned`, which `None` does identically.
            // Cheap byte pre-filter: without it every `event_msg` and
            // `response_item` line would pay a failing shadow deserialize.
            if trimmed.contains(TURN_CONTEXT_LINE_MARKER)
                && let Some((shrunk, via_byte_shortcut)) =
                    turn_context_dedup.try_shrink_from_raw(trimmed, byte_shrink_disabled)
            {
                #[cfg(test)]
                {
                    counters.fast_shrink_hits += 1;
                    if via_byte_shortcut {
                        counters.byte_shrink_hits += 1;
                    }
                }
                #[cfg(not(test))]
                let _ = via_byte_shortcut;
                summary.observe_nonempty_line(None);
                items.push(RolloutItem::TurnContext(shrunk));
                return;
            }
            let parsed = match parse_rollout_line_before_legacy_filter(trimmed) {
                Ok(parsed) => parsed,
                Err(e) => {
                    summary.observe_nonempty_line(None);
                    warn!("failed to parse line as JSON: {trimmed:?}, error: {e}");
                    parse_errors = parse_errors.saturating_add(1);
                    return;
                }
            };
            summary.observe_nonempty_line(parsed.line.as_ref().ok());
            if !leading_significant_seen {
                match parsed.line.as_ref().ok().map(|line| &line.item) {
                    Some(RolloutItem::SessionMeta(meta_line)) => {
                        leading_significant_seen = true;
                        session_meta_line = Some(meta_line.clone());
                    }
                    Some(RolloutItem::ResponseItem(_)) => {
                        leading_significant_seen = true;
                    }
                    Some(
                        RolloutItem::Compacted(_)
                        | RolloutItem::TurnContext(_)
                        | RolloutItem::EventMsg(_),
                    )
                    | None => {}
                }
            }
            let Some(rollout_line) = parsed.after_legacy_filter() else {
                return;
            };
            match rollout_line {
                Ok(rollout_line) => match rollout_line.item {
                    RolloutItem::SessionMeta(session_meta_line) => {
                        // Use the FIRST SessionMeta encountered in the file as the canonical
                        // thread id and main session information. Keep all items intact.
                        if thread_id.is_none() {
                            thread_id = Some(session_meta_line.meta.id);
                        }
                        items.push(RolloutItem::SessionMeta(session_meta_line));
                    }
                    RolloutItem::ResponseItem(item) => {
                        items.push(RolloutItem::ResponseItem(item));
                    }
                    RolloutItem::Compacted(item) => {
                        items.push(RolloutItem::Compacted(item));
                    }
                    RolloutItem::TurnContext(mut item) => {
                        // Full parse already happened; apply the baseline typed
                        // comparison. When the record is kept in full it becomes
                        // the new baseline (typed + raw together).
                        turn_context_dedup.shrink_if_repeated(&mut item, trimmed);
                        items.push(RolloutItem::TurnContext(item));
                    }
                    RolloutItem::EventMsg(event) => {
                        // A retired/unmodeled item type deserializes to
                        // `TurnItem::Skipped`; drop the whole event so it never
                        // reaches history, projections, or analytics.
                        let item = RolloutItem::EventMsg(event);
                        if !is_skipped_rollout_item(&item) {
                            items.push(item);
                        }
                    }
                },
                Err(e) => {
                    trace!("failed to parse rollout line: {e}");
                    parse_errors = parse_errors.saturating_add(1);
                }
            }
        })?;

        tracing::debug!(
            "Resumed rollout with {} items, thread ID: {:?}, parse errors: {}",
            items.len(),
            thread_id,
            parse_errors,
        );
        let thread_item = summary.into_thread_item(path.to_path_buf(), /*updated_at*/ None);
        Ok(RolloutSnapshot {
            items,
            thread_id,
            parse_errors,
            thread_item,
            session_meta_line,
            #[cfg(test)]
            parse_counters: counters,
        })
    }

    #[cfg(any(test, feature = "test-support"))]
    pub async fn get_rollout_history(path: &Path) -> std::io::Result<InitialHistory> {
        let (items, thread_id, _parse_errors) = Self::load_rollout_items(path).await?;
        let conversation_id = thread_id
            .ok_or_else(|| IoError::other("failed to parse thread ID from rollout file"))?;

        if items.is_empty() {
            return Ok(InitialHistory::New);
        }

        info!("Resumed rollout successfully from {path:?}");
        Ok(InitialHistory::Resumed(ResumedHistory {
            conversation_id,
            history: items,
            rollout_path: Some(path.to_path_buf()),
        }))
    }

    /// Drain pending items before stopping the writer task.
    ///
    /// If draining fails, the writer stays alive so callers can continue retrying flush/shutdown.
    pub async fn shutdown(&self) -> std::io::Result<()> {
        let (tx_done, rx_done) = oneshot::channel();
        match self.tx.send(RolloutCmd::Shutdown { ack: tx_done }).await {
            Ok(_) => rx_done.await.map_err(|e| {
                self.writer_task.terminal_failure().unwrap_or_else(|| {
                    IoError::other(format!("failed waiting for rollout shutdown: {e}"))
                })
            })??,
            Err(e) => {
                if let Some(err) = self.writer_task.terminal_failure() {
                    warn!(
                        "failed to send rollout shutdown command because writer task failed: {err}"
                    );
                    return Err(err);
                }
                warn!("failed to send rollout shutdown command: {e}");
                return Err(IoError::other(format!(
                    "failed to send rollout shutdown command: {e}"
                )));
            }
        };
        Ok(())
    }
}

/// Fold one rollout item into the latest persisted subscription snapshot.
///
/// This is the single definition of "latest subscriptions" semantics: scanning
/// rollout items in file order, every `SessionMeta` that carries
/// `Some(subscriptions)` replaces the previous snapshot, so the result is the
/// **last** such snapshot, and `None` when no `SessionMeta` carries one. An
/// explicit `Some(Vec::new())` is a real snapshot (a cleared subscription set)
/// and wins over earlier ones.
///
/// Both the streaming file scan ([`RolloutRecorder::latest_subscriptions`]) and
/// callers that already hold parsed rollout items must use this function so the
/// two paths cannot drift.
fn observe_latest_subscriptions(
    latest: &mut Option<Vec<protocol::subscriptions::PersistedSubscription>>,
    item: &RolloutItem,
) {
    if let RolloutItem::SessionMeta(meta) = item
        && let Some(subscriptions) = meta.meta.subscriptions.as_ref()
    {
        *latest = Some(subscriptions.clone());
    }
}

/// Compute the latest persisted subscription snapshot from already-parsed
/// rollout items, using the same semantics as
/// [`RolloutRecorder::latest_subscriptions`].
pub fn latest_subscriptions_from_rollout_items(
    items: &[RolloutItem],
) -> Option<Vec<protocol::subscriptions::PersistedSubscription>> {
    let mut latest = None;
    for item in items {
        observe_latest_subscriptions(&mut latest, item);
    }
    latest
}

/// Resolve a rollout path that may be a segment container directory, matching
/// the full-snapshot reader. Callers that stream a segment must not open the
/// directory itself.
async fn resolve_fold_path(path: &Path) -> std::io::Result<PathBuf> {
    let path = if path.is_dir() {
        resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    trace!("Resuming rollout from {path:?}");
    Ok(path)
}

#[cfg(any(test, feature = "test-support"))]
async fn read_fold_segment(path: &Path) -> std::io::Result<String> {
    let path = resolve_fold_path(path).await?;
    let text = tokio::fs::read_to_string(path).await?;
    if text.trim().is_empty() {
        return Err(IoError::other("empty session file"));
    }
    Ok(text)
}

#[derive(serde::Deserialize)]
pub(crate) struct RolloutEnvelope {
    #[serde(rename = "timestamp")]
    _timestamp: String,
    #[serde(rename = "type")]
    pub(crate) item_type: String,
    #[serde(rename = "payload")]
    _payload: serde::de::IgnoredAny,
}

/// Envelope with only the payload discriminator decoded, used by callers that
/// keep a narrow set of event types. `payload` is re-parsed by the normal
/// parser only after this cheap check passes.
#[derive(serde::Deserialize)]
struct RolloutEnvelopePayloadType {
    #[serde(rename = "payload")]
    payload: PayloadTypeProbe,
}

#[derive(serde::Deserialize)]
struct PayloadTypeProbe {
    #[serde(rename = "type")]
    payload_type: String,
}

impl RolloutEnvelope {
    /// Returns `false` only when the payload discriminator is present and
    /// rejected. A missing or non-string discriminator falls back to the
    /// normal parser so unusual legacy shapes keep their old behavior.
    fn payload_type_matches(line: &str, select: &(dyn Fn(&str) -> bool + Sync)) -> bool {
        let Ok(probe) = serde_json::from_str::<RolloutEnvelopePayloadType>(line) else {
            return true;
        };
        select(&probe.payload.payload_type)
    }
}

/// Constant-time fast path for the loaded-resume projection.
///
/// The projection keeps only session metadata and `thread_run_config_updated`
/// events. `response_item`, `turn_context` and `compacted` payloads, and any
/// `event_msg` whose payload discriminator is a known event other than
/// `thread_run_config_updated`, can never contribute past the head and are the
/// bulk of a long rollout. Recognising them from the canonical
/// `{"timestamp":"..","type":"..","payload":{` prefix avoids lexing megabytes of
/// payload just to discard the item.
///
/// It rejects anything it cannot prove harmless: non-canonical whitespace,
/// truncated writes, trailing data, a duplicate `payload` key, any top-level key
/// after the payload (including a repeated `type` in any spelling), an appended
/// object, and unknown item types. Those fall back to the envelope check and
/// then the normal parser, so retained items and last-key semantics match it.
///
/// The one deliberate difference is `parse_errors`: the bracket check proves
/// structure, not JSON validity, so a canonical-prefix line with a trailing
/// comma or an invalid escape is skipped instead of counted. Validating it
/// would mean lexing every payload again, which costs the whole speedup. That
/// counter is only reported by the separate `load_rollout_items` extraction
/// path, never by this projection's caller, and no such line exists in the
/// large real archives this was measured on.
///
/// That caveat applies to every item type this skips, including the
/// `event_msg` lines added for the warm-head scan: a canonical, brace-balanced
/// event whose payload is not valid JSON is skipped rather than counted. An
/// unknown discriminator always falls back to the typed parser, so genuine
/// parse errors on unfamiliar events are still reported.
///
/// Retained items are never affected. For an `event_msg`, the payload's first
/// `type` decides, but the typed parser's DOM fallback is last-key-wins, so a
/// duplicate `type` later in the object could otherwise retain a line the fast
/// path drops. To keep retained semantics identical the fast path also falls
/// back when `thread_run_config_updated` appears anywhere else in the line.
fn is_skippable_loaded_resume_item(text: &str) -> bool {
    const TIMESTAMP_PREFIX: &str = "{\"timestamp\":\"";
    let Some(after_timestamp) = text.as_bytes().strip_prefix(TIMESTAMP_PREFIX.as_bytes()) else {
        return false;
    };
    let Some(timestamp_end) = after_timestamp
        .iter()
        .take(65)
        .position(|byte| matches!(byte, b'"' | b'\\'))
    else {
        return false;
    };
    let rest = &text[TIMESTAMP_PREFIX.len() + timestamp_end..];
    let Some(rest) = rest.strip_prefix("\",\"type\":\"") else {
        return false;
    };
    let Some(type_end) = rest
        .as_bytes()
        .iter()
        .position(|byte| *byte == b'"' || *byte == b'\\')
    else {
        return false;
    };
    let item_type = &rest[..type_end];
    if !matches!(
        item_type,
        "response_item" | "turn_context" | "compacted" | "event_msg"
    ) {
        return false;
    }
    // The payload's opening brace is part of the prefix above.
    let Some(payload) = rest[type_end..].strip_prefix("\",\"payload\":{") else {
        return false;
    };
    // The payload must be the envelope's last top-level key: any key appended
    // after it, including a repeated `type`/`payload` in any spacing or
    // `\uXXXX` spelling, makes the payload close early, so `payload_closes_envelope`
    // rejects the line and the normal parser keeps its last-key semantics. A
    // second `payload` key is checked directly as well.
    let structurally_closed =
        memchr::memmem::find_iter(text.as_bytes(), b"\"payload\":").count() == 1
            && payload_closes_envelope(payload);

    if item_type != "event_msg" {
        return structurally_closed;
    }

    // Past the head the projection only keeps `thread_run_config_updated`
    // events, so every other known event is discarded. Deciding that from the
    // payload's *first* top-level key (`type`, which the canonical prefix above
    // already fixed) avoids lexing multi-megabyte payloads such as
    // `token_count` and `thread_context_usage_updated`.
    //
    // The value is read structurally, not with a regex: if `type` is not the
    // payload's first key, the prefix does not match and the line falls back,
    // so a nested `type` can never be mistaken for the discriminator.
    let Some(after_first_key) = payload.strip_prefix("\"type\":\"") else {
        return false;
    };
    let Some(discriminator_end) = after_first_key
        .as_bytes()
        .iter()
        .position(|byte| matches!(byte, b'"' | b'\\'))
    else {
        return false;
    };
    let discriminator = &after_first_key[..discriminator_end];
    if discriminator == "thread_run_config_updated" {
        // Retained; let the typed parser decode it.
        return false;
    }
    // An unknown discriminator must reach the typed parser so it keeps its
    // existing error accounting instead of being silently dropped.
    if !protocol::protocol::EventMsg::is_known_discriminator(discriminator) {
        return false;
    }
    // The payload's first `type` is not the retained event, but a duplicate
    // `type` later in the same object would be collapsed to last-key-wins by
    // the typed parser's DOM fallback. If that later value is a valid
    // `thread_run_config_updated`, the typed parser retains the line while
    // reading only the first discriminator here would drop it. Keep retained
    // semantics identical by falling back whenever the config discriminator
    // appears anywhere else in the line. This only affects corrupted /
    // hand-edited input (the writer never emits duplicate keys); a payload that
    // merely quotes this string also falls back, costing speed but never
    // correctness. Real archives contain no such line past the head.
    //
    // Known exemption: this is a literal byte search, so a later duplicate
    // `type` whose value is spelled with a JSON unicode escape (e.g.
    // `thread_run_config_updat\u0065d`) decodes to the same variant for the
    // typed parser but is not matched here. Such a line would be skipped and
    // could drop the retained config. That spelling is hand-edited/foreign
    // only — the writer emits the ASCII name unescaped and never duplicates
    // keys — and closing it would mean a JSON-string-aware scan of the whole
    // payload, which costs the speedup for a shape no real archive contains.
    let has_later_config =
        memchr::memmem::find(text.as_bytes(), b"thread_run_config_updated").is_some();
    structurally_closed && !has_later_config
}

/// Cheap tail check for a canonical line.
///
/// This is not a JSON parser. It walks only `{`/`}` with SIMD search and
/// requires the payload object to close exactly one byte before the end, i.e.
/// the line's last two bytes are the payload's `}` and the envelope's `}`.
/// That is what proves the payload is the envelope's last top-level key, so a
/// duplicate `type` or `payload` key appended after it (in any spacing or
/// escape form) makes the scan close early and the line falls back.
///
/// A payload whose *text* contains braces also closes early here and falls
/// back; that only costs speed, never correctness. What this check cannot see
/// is JSON validity: a canonical line with a trailing comma or an invalid
/// escape is still skipped rather than counted in `parse_errors`, which is the
/// documented difference from the typed parser.
fn payload_closes_envelope(payload: &str) -> bool {
    let bytes = payload.as_bytes();
    if bytes.len() < 2 || bytes[bytes.len() - 1] != b'}' {
        return false;
    }
    let mut depth = 1usize;
    let mut cursor = 0usize;
    while cursor < bytes.len() {
        let rest = &bytes[cursor..];
        let Some(close) = memchr::memchr(b'}', rest) else {
            return false;
        };
        let opens = memchr::memchr_iter(b'{', &rest[..close]).count();
        depth += opens;
        let Some(next) = depth.checked_sub(1) else {
            return false;
        };
        depth = next;
        if depth == 0 {
            return cursor + close + 1 == bytes.len() - 1;
        }
        cursor += close + 1;
    }
    false
}

/// The original, whitespace-tolerant check: an envelope that parses and is
/// not an `event_msg` cannot contribute past the head.
fn is_skippable_by_envelope(text: &str) -> bool {
    serde_json::from_str::<RolloutEnvelope>(text)
        .is_ok_and(|envelope| envelope.item_type != "event_msg")
}

fn is_canonical_prepared_recovery_usage_event(text: &str) -> bool {
    let Some(after_timestamp_key) = text.as_bytes().strip_prefix(b"{\"timestamp\":\"") else {
        return false;
    };
    let Some(timestamp_end) = after_timestamp_key
        .iter()
        .take(65)
        .position(|byte| matches!(byte, b'"' | b'\\'))
    else {
        return false;
    };
    if !after_timestamp_key[timestamp_end..]
        .starts_with(b"\",\"type\":\"event_msg\",\"payload\":{\"type\":\"thread_context_usage_updated\",")
    {
        return false;
    }
    // The prefix only selects a parser. A successful typed parse of this exact
    // variant needs neither the envelope scan nor the legacy filter.
    matches!(
        serde_json::from_str::<RolloutLine>(text),
        Ok(RolloutLine {
            item: RolloutItem::EventMsg(protocol::protocol::EventMsg::ThreadContextUsageUpdated(_)),
            ..
        })
    )
}

fn is_prepared_recovery_item(item: &RolloutItem) -> bool {
    matches!(item, RolloutItem::Compacted(_))
        || matches!(
            item,
            RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(event))
                if matches!(&event.item, protocol::items::TurnItem::InjectedContext(_))
        )
}

/// Payload discriminators kept by `load_restart_history_items`.
///
/// `TurnStarted` serializes as `task_started` and accepts `turn_started` as a
/// legacy alias, so both spellings must survive the cheap pre-filter.
fn is_restart_history_event_type(event_type: &str) -> bool {
    matches!(
        event_type,
        "task_started"
            | "turn_started"
            | "user_message"
            | "turn_aborted"
            | "thread_run_config_updated"
    )
}

/// Select one already-trimmed rollout line through the shared narrow-parse
/// pipeline used by the selected-item folds.
fn select_rollout_line(
    trimmed: &str,
    selectable_types: &[&str],
    select_payload_type: Option<&(dyn Fn(&str) -> bool + Sync)>,
    select_item: &impl Fn(&RolloutItem) -> bool,
) -> Option<RolloutItem> {
    if is_canonical_prepared_recovery_usage_event(trimmed) {
        return None;
    }
    // Sound necessary condition: the parsed envelope type is one of
    // `selectable_types` only if that type's characters appear in the line,
    // either literally or as `\uXXXX` escapes. This holds because every
    // `selectable_types` entry is currently ASCII letters, digits and `_`, and
    // `\uXXXX` is the only JSON escape that can produce such a character
    // (`\/`, `\"`, `\\` and the control escapes cannot). If a future type
    // name ever contains `/`, `"` or `\`, this fallback must be widened. When
    // neither a literal name nor any `\u` is present the line cannot be
    // selected, so skipping it is exactly equivalent to parsing and rejecting
    // it. This is not a looser parser: matching lines still go through the
    // full envelope parse and the typed parser unchanged. The only observable
    // difference is that a malformed line which names none of these types no
    // longer logs a `warn!`; the returned items are identical because it was
    // never selectable.
    if !trimmed.contains("\\u") && !selectable_types.iter().any(|name| trimmed.contains(name)) {
        return None;
    }
    // Envelope errors require the old parser's DOM fallback, including its
    // last-key behavior for duplicate fields.
    if let Ok(envelope) = serde_json::from_str::<RolloutEnvelope>(trimmed) {
        if !selectable_types.contains(&envelope.item_type.as_str()) {
            return None;
        }
        if let Some(select_payload_type) = select_payload_type
            && !RolloutEnvelope::payload_type_matches(trimmed, select_payload_type)
        {
            return None;
        }
    }
    match parse_rollout_line_before_legacy_filter(trimmed) {
        Ok(parsed) => match parsed.after_legacy_filter() {
            Some(Ok(line)) if select_item(&line.item) => Some(line.item),
            Some(Err(err)) => {
                trace!("failed to parse rollout line: {err}");
                None
            }
            _ => None,
        },
        Err(err) => {
            warn!("failed to parse line as JSON: {trimmed:?}, error: {err}");
            None
        }
    }
}

/// Whether `item` belongs in the narrow runtime-restart history projection.
pub fn is_restart_history_item(item: &RolloutItem) -> bool {
    matches!(
        item,
        RolloutItem::EventMsg(
            protocol::protocol::EventMsg::TurnStarted(_)
                | protocol::protocol::EventMsg::UserMessage(_)
                | protocol::protocol::EventMsg::ThreadRunConfigUpdated(_)
                | protocol::protocol::EventMsg::TurnAborted(protocol::protocol::TurnAbortedEvent {
                    reason: protocol::protocol::TurnAbortReason::Interrupted,
                    ..
                })
        )
    )
}

/// Whether `item` maps to an agent status. Kept exactly in sync with
/// `agent_runtime::status::agent_status_from_event`.
///
/// Only the test-only `load_last_agent_status_event` helper consumes this, so
/// it is gated to avoid shipping an unused public helper.
#[cfg(test)]
pub fn is_agent_status_item(item: &RolloutItem) -> bool {
    matches!(
        item,
        RolloutItem::EventMsg(
            protocol::protocol::EventMsg::TurnStarted(_)
                | protocol::protocol::EventMsg::TurnComplete(_)
                | protocol::protocol::EventMsg::TurnAborted(_)
                | protocol::protocol::EventMsg::Error(_)
                | protocol::protocol::EventMsg::ShutdownComplete
        )
    )
}

// Public summary/leading metadata must observe the typed result before the
// legacy ghost filter. Keep both phases available to that caller.
struct ParsedRolloutLine {
    line: serde_json::Result<RolloutLine>,
    legacy_value: Option<Value>,
}

fn parse_rollout_line_before_legacy_filter(text: &str) -> serde_json::Result<ParsedRolloutLine> {
    match serde_json::from_str::<RolloutLine>(text) {
        Ok(line) if !rollout_line_needs_legacy_filter(&line) => Ok(ParsedRolloutLine {
            line: Ok(line), legacy_value: None,
        }),
        _ => {
            let value: Value = serde_json::from_str(text)?;
            Ok(ParsedRolloutLine {
                line: serde_json::from_value(value.clone()), legacy_value: Some(value),
            })
        }
    }
}

impl ParsedRolloutLine {
    fn after_legacy_filter(self) -> Option<serde_json::Result<RolloutLine>> {
        match self.legacy_value {
            Some(mut value) => {
                let compacted = value.get("type").and_then(Value::as_str) == Some("compacted");
                if strip_legacy_ghost_snapshot_rollout_line(&mut value) {
                    trace!("skipping legacy ghost_snapshot rollout line");
                    return None;
                }
                Some(if compacted { serde_json::from_value(value) } else { self.line })
            }
            None => Some(self.line),
        }
    }
}

/// Shrinks `TurnContext` snapshot payloads that repeat the previous turn's
/// content for the same prepared display id.
///
/// Long resumed sessions persist one full `init_context_snapshot` per turn even
/// though consecutive turns reuse the same initialization payload: the measured
/// 167MB session carries 79 copies (77 identical + 2 of an earlier variant) of
/// a 2.09MB snapshot. Parsing every copy materializes ~168MB of `String`s that
/// survive as `RolloutSnapshot::items`, which is the dominant resume peak.
///
/// The shrink keeps the identity fields (`id`/`kind`/`title`/`preview`/...)
/// and only clears the `sections` payload of both `prepared_display_item` and
/// `assembly`, matching `slim_turn_context_payload`'s existing display shape.
/// The reader restores the payload via `resolve_prepared_sections_backward`,
/// which is the read-side mirror of the identity-only write rule.
///
/// Equivalence rests on shrinking only when the *immediately preceding*
/// `TurnContext` with the same prepared id carries byte-identical content. Two
/// tempting alternatives are both wrong:
///
/// * deduplicating by `prepared id` alone collapses an older variant into the
///   newer one (the measured file's first records are an 8-section variant, so
///   the reference would lose a section);
/// * keeping only the *first* occurrence of each content hash breaks when
///   content alternates (`A, B, A`), because backward resolution looks for the
///   nearest earlier full record and would find the stale `A` instead of `B`.
///
/// Shrinking on "same content as the previous turn for this id" always leaves
/// the nearest earlier full record in place, so backward resolution is exact
/// for any content sequence. The worst case degrades to no shrink at all,
/// which is the safe direction.
#[derive(Default)]
struct TurnContextDedupState {
    /// Last seen (prepared display item, assembly) per prepared display id.
    ///
    /// The whole snapshot pair is compared, not just `sections`, so a change in
    /// any identity field also forces a full record to be retained.
    last_by_id: std::collections::HashMap<String, DedupBaseline>,
}

// Test-only kill switch for the byte shortcut, so a test can prove that
// forcing every line through the typed shadow yields identical items.
//
// Thread-local so parallel tests cannot flip each other's switch. The full
// parse runs on the blocking pool, so the value is read on the caller's thread
// before the offload and handed to the parse explicitly.
#[cfg(test)]
thread_local! {
    static BYTE_SHRINK_DISABLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn set_byte_shrink_disabled(disabled: bool) {
    BYTE_SHRINK_DISABLED.with(|flag| flag.set(disabled));
}

#[cfg(test)]
fn byte_shrink_disabled() -> bool {
    BYTE_SHRINK_DISABLED.with(std::cell::Cell::get)
}

#[cfg(not(test))]
fn byte_shrink_disabled() -> bool {
    false
}

type SnapshotPair = (
    protocol::items::InjectedContextItem,
    Option<protocol::protocol::InjectedContextEnvelope>,
);

/// One durable record's baselines, keyed by prepared display id.
///
/// `typed` is exactly what the original comparison kept. `raw` holds the raw
/// JSON text of the same record's two `sections` payloads so a repeated turn can
/// be recognised without materialising them. Both halves are written together,
/// and only from the keep-full branch, so they always describe one record.
struct DedupBaseline {
    typed: SnapshotPair,
    raw: Option<RawSections>,
    /// Byte-level shortcut input for the same record, when it could be located.
    snapshot: Option<RawSnapshotBaseline>,
}

/// Raw JSON text of one record's `sections` payloads.
///
/// `assembly` is `None` when the record had no assembly envelope, which is
/// distinct from an empty array `[]`.
struct RawSections {
    prepared: String,
    assembly: Option<String>,
}

/// The last record whose full payload was kept, stored so a later line can be
/// recognised by comparing bytes instead of re-parsing them.
///
/// `span` is the raw JSON text of that record's `init_context_snapshot` value
/// and `shrunk_json` is that same snapshot with both `sections` arrays cleared,
/// which is exactly the shape `shrink_if_repeated` produces. When a later line
/// carries an identical snapshot text, the shortcut splices the shrunk form in,
/// parses the small remainder, and gets the same item the typed path would.
struct RawSnapshotBaseline {
    /// Raw JSON text of the snapshot value.
    span: Vec<u8>,
    /// Raw bytes from the end of the snapshot value to the end of the line.
    ///
    /// `serde_json` writes the same trailing fields after the snapshot on every
    /// line, so a byte-identical tail lets a later line locate the snapshot end
    /// from the line end without scanning the 2 MB object.
    suffix: Vec<u8>,
    shrunk_json: Vec<u8>,
}

/// Key that introduces the snapshot value a `turn_context` payload carries.
const SNAPSHOT_VALUE_MARKER: &[u8] = b"\"init_context_snapshot\":";

/// End offset (exclusive) of the JSON object that starts at `start`.
///
/// Mirrors the string-aware brace scan used elsewhere in this crate: strings are
/// skipped whole with backslash-parity escape handling, so a brace inside a
/// string can never close the object early. Returns `None` for anything it
/// cannot close, which callers treat as "decline the fast path".
fn json_object_end(bytes: &[u8], start: usize) -> Option<usize> {
    if bytes.get(start) != Some(&b'{') {
        return None;
    }
    let mut depth = 0usize;
    let mut cursor = start;
    while cursor < bytes.len() {
        let found = memchr::memchr3(b'"', b'{', b'}', &bytes[cursor..])?;
        let index = cursor + found;
        match bytes[index] {
            b'"' => {
                let mut next = index + 1;
                loop {
                    let quote = memchr::memchr(b'"', &bytes[next..])?;
                    let quote_index = next + quote;
                    let mut backslashes = 0usize;
                    let mut probe = quote_index;
                    while probe > 0 && bytes[probe - 1] == b'\\' {
                        backslashes += 1;
                        probe -= 1;
                    }
                    next = quote_index + 1;
                    if backslashes % 2 == 0 {
                        break;
                    }
                }
                cursor = next;
            }
            b'{' => {
                depth += 1;
                cursor = index + 1;
            }
            _ => {
                depth = depth.checked_sub(1)?;
                if depth == 0 {
                    return Some(index + 1);
                }
                cursor = index + 1;
            }
        }
    }
    None
}

/// Start offset of the `init_context_snapshot` value in a `turn_context` line.
///
/// Declines when the marker is missing or appears more than once: a duplicate
/// key makes serde's result ambiguous, so the shortcut must not guess. It also
/// requires the value to start at `{`, so a marker that only appears inside a
/// string cannot be mistaken for the real key.
fn locate_snapshot_start(bytes: &[u8]) -> Option<usize> {
    let marker = memchr::memmem::find(bytes, SNAPSHOT_VALUE_MARKER)?;
    let value_start = marker + SNAPSHOT_VALUE_MARKER.len();
    if memchr::memmem::find(&bytes[value_start..], SNAPSHOT_VALUE_MARKER).is_some() {
        return None;
    }
    (bytes.get(value_start) == Some(&b'{')).then_some(value_start)
}

/// Cheap pre-filter for the resume fast path.
///
/// Rollout lines are written by `serde_json::to_string`, so a turn-context line
/// always contains this exact substring. A file with unusual whitespace simply
/// never takes the fast path and falls back to the baseline parse, so this can
/// never change behaviour.
const TURN_CONTEXT_LINE_MARKER: &str = "\"type\":\"turn_context\"";

/// Shadow of [`protocol::protocol::RolloutLine`], restricted to `turn_context`.
///
/// Deserialising this never materialises a `sections` payload: both arrays stay
/// borrowed as raw JSON. That is what makes the resume fast path cheap.
#[derive(serde::Deserialize)]
#[serde(bound(deserialize = "'de: 'a"))]
struct TurnContextLineShadow<'a> {
    /// Required by [`protocol::protocol::RolloutLine`], so a successful shadow
    /// parse implies the full parse would also succeed and the fast path can
    /// never admit a line the baseline would have rejected.
    #[serde(rename = "timestamp")]
    _timestamp: String,
    #[serde(rename = "type")]
    kind: String,
    payload: TurnContextShadow<'a>,
}

/// Shadow of [`protocol::protocol::TurnContextItem`].
///
/// `deny_unknown_fields` is deliberate: if `TurnContextItem` ever gains a field,
/// this shadow stops deserialising and the caller falls back to the full parse.
/// Structure drift then costs a little performance instead of silently dropping
/// data. Optionality mirrors the real type one for one.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "'de: 'a"))]
struct TurnContextShadow<'a> {
    #[serde(default)]
    turn_id: Option<String>,
    #[serde(default)]
    trace_id: Option<String>,
    cwd: PathBuf,
    #[serde(default)]
    current_date: Option<String>,
    #[serde(default)]
    timezone: Option<String>,
    approval_policy: protocol::protocol::AskForApproval,
    sandbox_policy: protocol::protocol::SandboxPolicy,
    #[serde(default)]
    permission_profile: Option<protocol::models::PermissionProfile>,
    network: Option<protocol::protocol::TurnContextNetworkItem>,
    #[serde(default)]
    file_system_sandbox_policy: Option<protocol::permissions::FileSystemSandboxPolicy>,
    model: String,
    personality: Option<protocol::config_types::Personality>,
    #[serde(default)]
    collaboration_mode: Option<protocol::config_types::CollaborationMode>,
    effort: Option<protocol::openai_models::ReasoningEffort>,
    summary: protocol::config_types::ReasoningSummary,
    user_instructions: Option<String>,
    developer_instructions: Option<String>,
    #[serde(default)]
    init_context_snapshot: Option<SnapshotShadow<'a>>,
    final_output_json_schema: Option<Value>,
    truncation_policy: Option<protocol::protocol::TruncationPolicy>,
}

/// Shadow of [`protocol::protocol::InitContextSnapshot`].
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, bound(deserialize = "'de: 'a"))]
struct SnapshotShadow<'a> {
    #[serde(default)]
    developer_sections: Vec<String>,
    #[serde(default)]
    contextual_user_sections: Vec<String>,
    #[serde(default)]
    prepared_display_item: Option<PreparedShadow<'a>>,
    #[serde(default)]
    assembly: Option<AssemblyShadow<'a>>,
}

/// Shadow of [`protocol::items::InjectedContextItem`] with borrowed sections.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
struct PreparedShadow<'a> {
    id: String,
    #[serde(default)]
    kind: Option<protocol::items::InjectedContextKind>,
    #[serde(default)]
    injection_reason: Option<String>,
    title: String,
    preview: String,
    #[serde(borrow)]
    sections: &'a serde_json::value::RawValue,
}

/// Shadow of [`protocol::protocol::InjectedContextEnvelope`] with borrowed
/// sections.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase", bound(deserialize = "'de: 'a"))]
struct AssemblyShadow<'a> {
    id: String,
    #[serde(default)]
    injection_reason: Option<String>,
    #[serde(borrow)]
    sections: &'a serde_json::value::RawValue,
}

impl TurnContextShadow<'_> {
    /// Rebuild the real item with both `sections` arrays emptied.
    ///
    /// This is exactly the shape [`TurnContextDedupState::shrink_if_repeated`]
    /// produces for a repeated snapshot, so both paths are interchangeable
    /// downstream.
    fn into_shrunk(self) -> protocol::protocol::TurnContextItem {
        let init_context_snapshot = self.init_context_snapshot.map(|snapshot| {
            protocol::protocol::InitContextSnapshot {
                developer_sections: snapshot.developer_sections,
                contextual_user_sections: snapshot.contextual_user_sections,
                prepared_display_item: snapshot.prepared_display_item.map(|prepared| {
                    protocol::items::InjectedContextItem {
                        id: prepared.id,
                        kind: prepared.kind,
                        injection_reason: prepared.injection_reason,
                        title: prepared.title,
                        preview: prepared.preview,
                        sections: Vec::new(),
                    }
                }),
                assembly: snapshot.assembly.map(|assembly| {
                    protocol::protocol::InjectedContextEnvelope {
                        id: assembly.id,
                        injection_reason: assembly.injection_reason,
                        sections: Vec::new(),
                    }
                }),
            }
        });
        protocol::protocol::TurnContextItem {
            turn_id: self.turn_id,
            trace_id: self.trace_id,
            cwd: self.cwd,
            current_date: self.current_date,
            timezone: self.timezone,
            approval_policy: self.approval_policy,
            sandbox_policy: self.sandbox_policy,
            permission_profile: self.permission_profile,
            network: self.network,
            file_system_sandbox_policy: self.file_system_sandbox_policy,
            model: self.model,
            personality: self.personality,
            collaboration_mode: self.collaboration_mode,
            effort: self.effort,
            summary: self.summary,
            user_instructions: self.user_instructions,
            developer_instructions: self.developer_instructions,
            init_context_snapshot,
            final_output_json_schema: self.final_output_json_schema,
            truncation_policy: self.truncation_policy,
        }
    }
}

impl TurnContextDedupState {
    /// Try to shrink a `turn_context` line without materialising its sections.
    ///
    /// Must run *before* the full parse: it borrows both `sections` arrays as raw
    /// JSON and only builds a typed item when the line is provably identical to
    /// the recorded baseline.
    ///
    /// Returns `Some((item, via_byte_shortcut))` with both `sections` cleared,
    /// matching exactly what [`Self::shrink_if_repeated`] would produce for the
    /// same input. `via_byte_shortcut` reports whether the byte-identical
    /// shortcut proved it (as opposed to the typed shadow comparison); the
    /// caller aggregates that count for tests, and release builds ignore it.
    /// Returns `None` for every other line; the caller must then run the full
    /// parse and call [`Self::shrink_if_repeated`], keeping dedup decisions
    /// identical to the baseline.
    fn try_shrink_from_raw(
        &self,
        trimmed: &str,
        byte_shrink_disabled: bool,
    ) -> Option<(protocol::protocol::TurnContextItem, bool)> {
        if !byte_shrink_disabled
            && let Some(item) = self.try_shrink_from_identical_bytes(trimmed)
        {
            return Some((item, true));
        }
        let shadow: TurnContextLineShadow = serde_json::from_str(trimmed).ok()?;
        if shadow.kind != "turn_context" {
            return None;
        }
        let snapshot = shadow.payload.init_context_snapshot.as_ref()?;
        let prepared = snapshot.prepared_display_item.as_ref()?;
        let baseline = self.last_by_id.get(&prepared.id)?;
        let raw = baseline.raw.as_ref()?;

        // These four conditions together are exactly the baseline's
        // whole-`SnapshotPair` equality (`prepared == previous.0 &&
        // assembly == previous.1`), with the large payloads compared as raw
        // text: 1) `prepared` fields other than `sections`; 2) `prepared.sections`
        // raw text; 3) `assembly` fields other than `sections`; 4)
        // `assembly.sections` raw text. Dropping any one would shrink a line the
        // baseline keeps full.
        let prepared_identity_matches = {
            let previous = &baseline.typed.0;
            previous.id == prepared.id
                && previous.kind == prepared.kind
                && previous.injection_reason == prepared.injection_reason
                && previous.title == prepared.title
                && previous.preview == prepared.preview
        };
        let prepared_sections_match = raw.prepared == prepared.sections.get();
        let assembly_identity_matches =
            match (baseline.typed.1.as_ref(), snapshot.assembly.as_ref()) {
                (None, None) => true,
                (Some(previous), Some(current)) => {
                    previous.id == current.id
                        && previous.injection_reason == current.injection_reason
                }
                _ => false,
            };
        let assembly_sections_match = match (raw.assembly.as_deref(), snapshot.assembly.as_ref()) {
            (None, None) => true,
            (Some(sections), Some(current)) => sections == current.sections.get(),
            _ => false,
        };
        if !(prepared_identity_matches
            && prepared_sections_match
            && assembly_identity_matches
            && assembly_sections_match)
        {
            return None;
        }
        Some((shadow.payload.into_shrunk(), false))
    }

    /// Shrinks a line whose snapshot is byte-identical to a kept baseline.
    ///
    /// This is a *one-way* shortcut: identical bytes imply identical parsed
    /// values, so the typed comparison in [`Self::shrink_if_repeated`] would
    /// accept the record. Anything this cannot prove is declined, and the
    /// caller then runs the authoritative shadow comparison.
    ///
    /// The win is that the 2 MB snapshot never reaches serde: it is replaced by
    /// the baseline's already-shrunk snapshot before parsing, so only the small
    /// remainder is deserialized.
    fn try_shrink_from_identical_bytes(
        &self,
        trimmed: &str,
    ) -> Option<protocol::protocol::TurnContextItem> {
        // Nothing to match against yet (first record, or no locatable baseline):
        // skip the marker scan entirely. This is the common case for small
        // rollouts, where the scan would only ever fail.
        if !self
            .last_by_id
            .values()
            .any(|baseline| baseline.snapshot.is_some())
        {
            return None;
        }
        let bytes = trimmed.as_bytes();
        let value_start = locate_snapshot_start(bytes)?;
        // The trailing fields after the snapshot are written identically on
        // every line, so comparing that fixed-length tail locates the snapshot
        // end from the line end without scanning the 2 MB object.
        let (baseline_id, snapshot_baseline) =
            self.last_by_id.iter().find_map(|(id, baseline)| {
                let snapshot = baseline.snapshot.as_ref()?;
                if bytes.len() < snapshot.suffix.len() + value_start {
                    return None;
                }
                let tail_start = bytes.len() - snapshot.suffix.len();
                if bytes[tail_start..] != snapshot.suffix[..] {
                    return None;
                }
                // The snapshot must be exactly the baseline's byte span.
                if tail_start < value_start
                    || &bytes[value_start..tail_start] != snapshot.span.as_slice()
                {
                    return None;
                }
                Some((id, snapshot))
            })?;
        let value_end = bytes.len() - snapshot_baseline.suffix.len();

        // Replace the huge snapshot with the baseline's shrunk form, so the
        // shadow parses only the small remainder. The resulting snapshot is
        // exactly `snapshot_baseline` with both `sections` cleared.
        let mut spliced =
            Vec::with_capacity(trimmed.len() - (value_end - value_start)
                + snapshot_baseline.shrunk_json.len());
        spliced.extend_from_slice(&bytes[..value_start]);
        spliced.extend_from_slice(&snapshot_baseline.shrunk_json);
        spliced.extend_from_slice(&bytes[value_end..]);
        let spliced = std::str::from_utf8(&spliced).ok()?;

        let shadow: TurnContextLineShadow = serde_json::from_str(spliced).ok()?;
        if shadow.kind != "turn_context" {
            return None;
        }
        let prepared = shadow
            .payload
            .init_context_snapshot
            .as_ref()?
            .prepared_display_item
            .as_ref()?;
        // Final guard: the record must still be the one the baseline describes.
        // A mismatch can only happen if the span was mis-located, and declining
        // here turns that into a fallback instead of a wrong shrink.
        if prepared.id != *baseline_id {
            return None;
        }
        Some(shadow.payload.into_shrunk())
    }

    /// Apply the baseline dedup rule to a fully parsed item.
    ///
    /// Returns `true` when the item was shrunk. This is the only place the
    /// baseline map is written, so the typed pair and the raw text always
    /// describe the same record.
    fn shrink_if_repeated(
        &mut self,
        item: &mut protocol::protocol::TurnContextItem,
        trimmed: &str,
    ) -> bool {
        let Some(snapshot) = item.init_context_snapshot.as_mut() else {
            return false;
        };
        let Some(prepared) = snapshot.prepared_display_item.as_ref() else {
            // Legacy text-only snapshots (`prepared_display_item: None` with
            // non-empty `developer_sections`) must stay verbatim: the display
            // upgrade path keys off those text sections, and they are small.
            return false;
        };
        if prepared.sections.is_empty() {
            // An identity-only record (written by the shrink-on-write path or a
            // previous resume) owns no payload, so it cannot serve as the
            // backward-resolution source. Recording it would replace the last
            // full baseline with an empty one and silently disable the raw fast
            // path for the rest of the file.
            return false;
        }
        let id = prepared.id.clone();
        // Compare against the last full record without cloning: repeated turns
        // are the common case, and a 2MB clone per turn would add churn on the
        // very path this change targets.
        let repeated = self.last_by_id.get(&id).is_some_and(|previous| {
            previous.typed.0 == *prepared && previous.typed.1 == snapshot.assembly
        });
        if repeated {
            // Same content as the previous turn for this id: keep identity,
            // drop the payload. `assembly` is a separate copy in durable
            // rollouts, so it has to be cleared too.
            if let Some(prepared) = snapshot.prepared_display_item.as_mut() {
                prepared.sections.clear();
            }
            if let Some(assembly) = snapshot.assembly.as_mut() {
                assembly.sections.clear();
            }
            return true;
        }
        let typed: SnapshotPair = (prepared.clone(), snapshot.assembly.clone());
        // Snapshot baseline for the byte shortcut: the exact text of this
        // record's snapshot plus that snapshot with both sections cleared, so a
        // later byte-identical line can skip the 2 MB parse.
        let snapshot_baseline = locate_snapshot_start(trimmed.as_bytes()).and_then(
            |value_start| {
                let value_end = json_object_end(trimmed.as_bytes(), value_start)?;
                let mut shrunk = snapshot.clone();
                if let Some(prepared) = shrunk.prepared_display_item.as_mut() {
                    prepared.sections.clear();
                }
                if let Some(assembly) = shrunk.assembly.as_mut() {
                    assembly.sections.clear();
                }
                Some(RawSnapshotBaseline {
                    span: trimmed.as_bytes()[value_start..value_end].to_vec(),
                    suffix: trimmed.as_bytes()[value_end..].to_vec(),
                    shrunk_json: serde_json::to_vec(&shrunk).ok()?,
                })
            },
        );
        // The raw baseline is read back from the same line that produced
        // `typed`, so the two entries always describe one record. A shadow
        // failure stores `None`, disabling the fast path for this id only.
        let raw = serde_json::from_str::<TurnContextLineShadow>(trimmed)
            .ok()
            .and_then(|shadow| shadow.payload.init_context_snapshot)
            .and_then(|snapshot| {
                let prepared = snapshot.prepared_display_item?;
                Some(RawSections {
                    prepared: prepared.sections.get().to_owned(),
                    assembly: snapshot
                        .assembly
                        .map(|assembly| assembly.sections.get().to_owned()),
                })
            });
        self.last_by_id.insert(
            id,
            DedupBaseline {
                typed,
                raw,
                snapshot: snapshot_baseline,
            },
        );
        false
    }
}

fn rollout_line_needs_legacy_filter(line: &RolloutLine) -> bool {
    match &line.item {
        RolloutItem::ResponseItem(protocol::models::ResponseItem::Other) => true,
        RolloutItem::Compacted(item) => item.replacement_history.as_ref().is_some_and(|history| {
            history.iter().any(|item| matches!(item, protocol::models::ResponseItem::Other))
        }),
        _ => false,
    }
}

fn strip_legacy_ghost_snapshot_rollout_line(value: &mut Value) -> bool {
    match value.get("type").and_then(Value::as_str) {
        Some("response_item") => value
            .get("payload")
            .is_some_and(is_legacy_ghost_snapshot_response_item),
        Some("compacted") => {
            if let Some(replacement_history) = value
                .get_mut("payload")
                .and_then(|payload| payload.get_mut("replacement_history"))
                .and_then(Value::as_array_mut)
            {
                replacement_history.retain(|item| !is_legacy_ghost_snapshot_response_item(item));
            }
            false
        }
        _ => false,
    }
}

fn is_legacy_ghost_snapshot_response_item(value: &Value) -> bool {
    value.get("type").and_then(Value::as_str) == Some("ghost_snapshot")
}

fn truncate_fs_page(
    mut page: ThreadsPage,
    page_size: usize,
    sort_key: ThreadSortKey,
) -> ThreadsPage {
    if page.items.len() <= page_size {
        return page;
    }
    page.items.truncate(page_size);
    page.next_cursor = page
        .items
        .last()
        .and_then(|item| cursor_from_thread_item(item, sort_key));
    page
}

fn page_from_filesystem_scan(
    page: ThreadsPage,
    sort_direction: SortDirection,
    page_size: usize,
    sort_key: ThreadSortKey,
) -> ThreadsPage {
    match sort_direction {
        SortDirection::Asc => page,
        SortDirection::Desc => truncate_fs_page(page, page_size, sort_key),
    }
}

async fn fill_missing_thread_item_metadata_from_state_db(
    state_db_ctx: Option<&dyn StateDbRuntime>,
    mut page: ThreadsPage,
) -> ThreadsPage {
    let Some(state_db_ctx) = state_db_ctx else {
        return page;
    };

    for item in &mut page.items {
        let Some(thread_id) = item.thread_id else {
            continue;
        };
        let metadata = match state_db_ctx.get_thread(thread_id).await {
            Ok(Some(metadata)) => metadata,
            Ok(None) => continue,
            Err(err) => {
                warn!(
                    "state db get_thread failed while overlaying filesystem scan thread metadata: {err}"
                );
                continue;
            }
        };
        fill_missing_thread_item_metadata(item, thread_item_from_state_metadata(metadata));
    }

    page
}

fn fill_missing_thread_item_metadata(item: &mut ThreadItem, state_item: ThreadItem) {
    let ThreadItem {
        path: _state_path,
        thread_id: _state_thread_id,
        forked_from_id: _state_forked_from_id,
        first_user_message,
        preview,
        title,
        cwd,
        git_branch,
        git_sha,
        git_origin_url,
        source,
        thread_source,
        root_thread_mode,
        system_thread,
        agent_nickname,
        agent_role,
        agent_path,
        thread_status,
        model_provider,
        cli_version,
        created_at,
        updated_at,
    } = state_item;

    if item.first_user_message.is_none() {
        item.first_user_message = first_user_message;
    }
    if item.preview.is_none() {
        item.preview = preview;
    }
    if item.title.is_none() {
        item.title = title;
    }
    if item.cwd.is_none() {
        item.cwd = cwd;
    }
    if git_branch.is_some() {
        item.git_branch = git_branch;
    }
    if git_sha.is_some() {
        item.git_sha = git_sha;
    }
    if git_origin_url.is_some() {
        item.git_origin_url = git_origin_url;
    }
    if item.source.is_none() {
        item.source = source;
    }
    if item.thread_source.is_none() {
        item.thread_source = thread_source;
    }
    if item.root_thread_mode.is_none() {
        item.root_thread_mode = root_thread_mode;
    }
    if item.system_thread.is_none() {
        item.system_thread = system_thread;
    }
    if item.agent_nickname.is_none() {
        item.agent_nickname = agent_nickname;
    }
    if item.agent_role.is_none() {
        item.agent_role = agent_role;
    }
    if item.agent_path.is_none() {
        item.agent_path = agent_path;
    }
    if item.thread_status.is_none() {
        item.thread_status = thread_status;
    }
    if item.model_provider.is_none() {
        item.model_provider = model_provider;
    }
    if item.cli_version.is_none() {
        item.cli_version = cli_version;
    }
    if item.created_at.is_none() {
        item.created_at = created_at;
    }
    if item.updated_at.is_none() {
        item.updated_at = updated_at;
    }
}

#[allow(clippy::too_many_arguments)]
async fn list_threads_from_files_desc(
    codex_home: &Path,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    model_providers: Option<&[String]>,
    cwd_filters: Option<&[PathBuf]>,
    default_provider: &str,
    archived: bool,
    // Titles live only in SQLite, so the file-backed scan cannot filter by
    // title. Search is handled by the caller (DB-authoritative when a state DB
    // is present; unfiltered degradation otherwise). The parameter is kept for
    // call-site symmetry but never triggers overfetch here.
    _search_term: Option<&str>,
) -> std::io::Result<ThreadsPage> {
    list_threads_from_files_desc_unfiltered(
        codex_home,
        page_size,
        cursor,
        sort_key,
        allowed_sources,
        model_providers,
        cwd_filters,
        default_provider,
        archived,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn list_threads_from_files_desc_unfiltered(
    codex_home: &Path,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    model_providers: Option<&[String]>,
    cwd_filters: Option<&[PathBuf]>,
    default_provider: &str,
    archived: bool,
) -> std::io::Result<ThreadsPage> {
    if archived {
        let root = codex_home.join(ARCHIVED_SESSIONS_SUBDIR);
        get_threads_in_root(
            root,
            page_size,
            cursor,
            sort_key,
            ThreadListConfig {
                allowed_sources,
                model_providers,
                cwd_filters,
                default_provider,
            },
        )
        .await
    } else {
        get_threads(
            codex_home,
            page_size,
            cursor,
            sort_key,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
        )
        .await
    }
}

#[allow(clippy::too_many_arguments)]
async fn list_threads_from_files_asc(
    codex_home: &Path,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    model_providers: Option<&[String]>,
    cwd_filters: Option<&[PathBuf]>,
    default_provider: &str,
    archived: bool,
    // Titles live only in SQLite, so the file-backed scan cannot filter by
    // title; search is handled by the caller. Kept for call-site symmetry.
    _search_term: Option<&str>,
) -> std::io::Result<ThreadsPage> {
    let mut all_items = Vec::new();
    let mut scanned_files = 0usize;
    let mut reached_scan_cap = false;
    let mut page_cursor = None;
    let scan_page_size = page_size.saturating_mul(8).clamp(256, 2048);
    loop {
        let page = list_threads_from_files_desc(
            codex_home,
            scan_page_size,
            page_cursor.as_ref(),
            sort_key,
            allowed_sources,
            model_providers,
            cwd_filters,
            default_provider,
            archived,
            /*search_term*/ None,
        )
        .await?;
        scanned_files = scanned_files.saturating_add(page.num_scanned_files);
        reached_scan_cap |= page.reached_scan_cap;
        all_items.extend(page.items);
        page_cursor = page.next_cursor;
        if page_cursor.is_none() {
            break;
        }
    }

    let mut keyed_items = all_items
        .into_iter()
        .filter_map(|item| thread_item_sort_key(&item, sort_key).map(|key| (key, item)))
        .collect::<Vec<_>>();
    keyed_items.sort_by_key(|(key, _)| *key);
    let mut all_items = keyed_items
        .into_iter()
        .map(|(_, item)| item)
        .collect::<Vec<_>>();

    if let Some(cursor) = cursor {
        let anchor = cursor.timestamp();
        let anchor_id = cursor.id();
        all_items.retain(|item| {
            thread_item_sort_key(item, sort_key).is_some_and(|key| {
                if let Some(anchor_id) = anchor_id {
                    key.0 > anchor || (key.0 == anchor && key.1 > anchor_id)
                } else {
                    key.0 > anchor
                }
            })
        });
    }

    let more_matches_available = all_items.len() > page_size || reached_scan_cap;
    all_items.truncate(page_size);
    let next_cursor = if more_matches_available {
        all_items
            .last()
            .and_then(|item| cursor_from_thread_item(item, sort_key))
    } else {
        None
    };

    Ok(ThreadsPage {
        items: all_items,
        next_cursor,
        num_scanned_files: scanned_files,
        reached_scan_cap,
    })
}

fn thread_item_sort_key(
    item: &ThreadItem,
    _sort_key: ThreadSortKey,
) -> Option<(OffsetDateTime, uuid::Uuid)> {
    // Rollout names no longer carry a timestamp, so both creation and update
    // ordering use the head segment's mtime with the uuid as tie-breaker.
    let id = layout::parse_uuid_from_rollout_path(&item.path)?;
    let updated_at = item.updated_at.as_deref().or(item.created_at.as_deref())?;
    let timestamp = OffsetDateTime::parse(updated_at, &Rfc3339).ok()?;
    Some((timestamp, id))
}

fn cursor_from_thread_item(item: &ThreadItem, sort_key: ThreadSortKey) -> Option<Cursor> {
    let (timestamp, id) = thread_item_sort_key(item, sort_key)?;
    Some(Cursor::new_with_id(timestamp, id))
}

struct LogFileInfo {
    /// Full path to the rollout file.
    path: PathBuf,

    /// Session ID (also embedded in filename).
    conversation_id: ThreadId,

    /// Timestamp for the start of the session.
    timestamp: OffsetDateTime,
}

#[derive(Clone, Debug, serde::Deserialize, serde::Serialize)]
struct SegmentManifest {
    version: u32,
    thread_id: ThreadId,
    head: String,
    segments: Vec<String>,
    updated_at: String,
}

#[derive(Clone, Debug)]
struct SegmentChain {
    manifest_path: PathBuf,
    thread_id: ThreadId,
    segments: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
struct PendingSegment {
    path: PathBuf,
    compact_written: bool,
    summary_written: bool,
}

impl SegmentChain {
    fn new(initial_path: PathBuf, thread_id: ThreadId) -> Self {
        match load_segment_manifest_for_path(initial_path.as_path()) {
            Ok(Some(manifest)) => {
                let manifest_path = segment_manifest_path_for_rollout(initial_path.as_path());
                let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new(""));
                let segments = manifest
                    .segments
                    .iter()
                    .map(|segment| base_dir.join(segment))
                    .collect();
                Self {
                    manifest_path,
                    thread_id: manifest.thread_id,
                    segments,
                }
            }
            Ok(None) | Err(_) => Self {
                manifest_path: segment_manifest_path_for_rollout(initial_path.as_path()),
                thread_id,
                segments: vec![initial_path],
            },
        }
    }

    fn head(&self) -> Option<&Path> {
        self.segments.last().map(PathBuf::as_path)
    }

    fn next_segment_path(&self) -> std::io::Result<PathBuf> {
        let current_head = self
            .head()
            .ok_or_else(|| IoError::other("segment chain has no head"))?;
        layout::next_segment_path(current_head, self.segments.len()).ok_or_else(|| {
            IoError::other(format!(
                "failed to derive next rollout segment path from {}",
                current_head.display()
            ))
        })
    }

    fn push_segment(&mut self, path: PathBuf) -> std::io::Result<SegmentManifest> {
        self.segments.push(path);
        self.to_manifest()
    }

    fn to_manifest(&self) -> std::io::Result<SegmentManifest> {
        let base_dir = self.manifest_path.parent().unwrap_or_else(|| Path::new(""));
        let mut segments = Vec::with_capacity(self.segments.len());
        for segment in &self.segments {
            let relative = segment.strip_prefix(base_dir).unwrap_or(segment.as_path());
            segments.push(relative.to_string_lossy().to_string());
        }
        let head = segments
            .last()
            .cloned()
            .ok_or_else(|| IoError::other("segment manifest has no head"))?;
        Ok(SegmentManifest {
            version: 1,
            thread_id: self.thread_id,
            head,
            segments,
            updated_at: OffsetDateTime::now_utc()
                .format(&Rfc3339)
                .unwrap_or_else(|_| "unknown".to_string()),
        })
    }
}

pub fn segment_manifest_path_for_rollout(path: &Path) -> PathBuf {
    layout::segment_manifest_path_for_rollout_path(path)
}

pub fn segment_paths_for_rollout(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let Some(manifest) = load_segment_manifest_for_path(path)? else {
        return Ok(vec![path.to_path_buf()]);
    };
    let manifest_path = segment_manifest_path_for_rollout(path);
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new(""));
    Ok(manifest
        .segments
        .into_iter()
        .map(|segment| base_dir.join(segment))
        .collect())
}

pub fn segmented_compaction_count_for_rollout_path(path: &Path) -> Option<u32> {
    let manifest = load_segment_manifest_for_path(path).ok().flatten()?;
    Some(manifest.segments.len().saturating_sub(1) as u32)
}

fn load_segment_manifest_for_path(path: &Path) -> std::io::Result<Option<SegmentManifest>> {
    let manifest_path = segment_manifest_path_for_rollout(path);
    if !manifest_path.exists() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(&manifest_path)?;
    let manifest = serde_json::from_str::<SegmentManifest>(&text).map_err(IoError::other)?;
    if manifest.version != 1 {
        return Err(IoError::other(format!(
            "unsupported rollout segment manifest version {} at {}",
            manifest.version,
            manifest_path.display()
        )));
    }
    Ok(Some(manifest))
}

pub async fn resolve_current_segment_path(path: &Path) -> std::io::Result<PathBuf> {
    resolve_current_segment_path_inner(path, false).await
}

/// Resolve the current segment without falling back to an older segment.
pub async fn resolve_current_segment_path_for_recovery(path: &Path) -> std::io::Result<PathBuf> {
    resolve_current_segment_path_inner(path, true).await
}

async fn resolve_current_segment_path_inner(path: &Path, require_head: bool) -> std::io::Result<PathBuf> {
    let manifest_path = segment_manifest_path_for_rollout(path);
    let Some(manifest) = load_segment_manifest_for_path(path)? else {
        if path.is_dir() {
            let base_path = layout::directory_base_segment_path(path);
            if tokio::fs::try_exists(base_path.as_path())
                .await
                .unwrap_or(false)
            {
                return Ok(base_path);
            }
        }
        return Ok(path.to_path_buf());
    };
    let base_dir = manifest_path.parent().unwrap_or_else(|| Path::new(""));
    let head = base_dir.join(manifest.head);
    if tokio::fs::try_exists(head.as_path()).await.unwrap_or(false) {
        Ok(head)
    } else if require_head {
        Err(IoError::new(std::io::ErrorKind::NotFound, "rollout head is missing"))
    } else {
        Ok(path.to_path_buf())
    }
}

async fn persist_segment_manifest(
    manifest_path: &Path,
    manifest: &SegmentManifest,
) -> std::io::Result<()> {
    if let Some(parent) = manifest_path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let temp_path = manifest_path.with_extension("segments.json.tmp");
    let json = serde_json::to_vec_pretty(manifest).map_err(IoError::other)?;
    tokio::fs::write(temp_path.as_path(), json).await?;
    tokio::fs::rename(temp_path, manifest_path).await
}

/// Resolve the thread id a resumed rollout belongs to.
///
/// Every segment the writer creates starts with its `session_meta` line, so the
/// common case reads exactly one line instead of scanning the whole file. The
/// result is validated against the file itself rather than trusting the caller:
/// a first line that is missing, unparsable, or not `session_meta` falls back to
/// the full scan, which keeps legacy single-file rollouts working unchanged.
///
/// Forked rollouts are excluded from the fast path: their first line is the new
/// thread's metadata (carrying `forked_from_id`) while the following line is the
/// copied parent metadata, and the scan has always resolved those to the parent.
async fn resume_thread_id(path: &Path) -> std::io::Result<ThreadId> {
    if let Some(thread_id) = read_leading_session_meta_thread_id(path).await? {
        return Ok(thread_id);
    }
    let meta_line = read_latest_session_meta_line(path, /*skip_other_types*/ true).await?;
    Ok(meta_line.meta.id)
}

/// Read only the first line and return its session id when it is an unforked
/// `session_meta`; anything else defers to the scan.
async fn read_leading_session_meta_thread_id(path: &Path) -> std::io::Result<Option<ThreadId>> {
    let file = tokio::fs::File::open(path).await?;
    let mut reader = tokio::io::BufReader::new(file);
    let mut first_line = String::new();
    // `read_line` stops at the first newline, so this never touches the rest of
    // the segment even when it is tens of megabytes.
    if reader.read_line(&mut first_line).await? == 0 {
        return Ok(None);
    }
    let trimmed = first_line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) else {
        return Ok(None);
    };
    match rollout_line.item {
        // A fork's leading meta describes the new thread, not the one the scan
        // resolves; keep the scan for it.
        RolloutItem::SessionMeta(meta_line) if meta_line.meta.forked_from_id.is_none() => {
            Ok(Some(meta_line.meta.id))
        }
        _ => Ok(None),
    }
}

async fn read_latest_session_meta_line(
    path: &Path,
    skip_other_types: bool,
) -> std::io::Result<SessionMetaLine> {
    // Reset before any early return (directory resolution, open, read errors) so
    // a failed or non-skipping scan can never leave a previous scan's counts
    // visible to a later test on the same thread.
    #[cfg(test)]
    NARROW_METADATA_SCAN_COUNTS.with(|counts| *counts.borrow_mut() = (0, 0));
    let path = if path.is_dir() {
        resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path.as_path()).await?;
    let reader = tokio::io::BufReader::new(file);
    let mut lines = reader.lines();
    let mut latest = None;
    let mut typed_decode_attempts = 0;
    let mut skipped_other_types = 0;
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if skip_other_types
            && let Ok(envelope) = serde_json::from_str::<RolloutEnvelope>(trimmed)
            && envelope.item_type != "session_meta"
        {
            skipped_other_types += 1;
            continue;
        }
        // Preserve direct typed parsing for metadata and ambiguous envelopes.
        typed_decode_attempts += 1;
        let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) else {
            continue;
        };
        if let RolloutItem::SessionMeta(meta_line) = rollout_line.item {
            latest = Some(meta_line);
        }
    }
    if skip_other_types {
        trace!(
            typed_decode_attempts,
            skipped_other_types,
            "resume session metadata scan"
        );
        #[cfg(test)]
        NARROW_METADATA_SCAN_COUNTS.with(|counts| {
            *counts.borrow_mut() = (skipped_other_types, typed_decode_attempts);
        });
    }
    latest.ok_or_else(|| {
        IoError::other(format!(
            "rollout at {} does not contain session metadata",
            path.display()
        ))
    })
}

/// Read the session metadata that identifies the thread owning `path`.
///
/// The owning id is the id of the **first** `session_meta` in the file (the same
/// rule the reader uses to decide rollout ownership). Among the records sharing
/// that id, the last one wins so later metadata updates (memory mode,
/// subscriptions, ...) are preserved.
///
/// This matters for forked rollouts: the file starts with the child's meta
/// (carrying `forked_from_id`) and then appends a copy of the parent's meta. A
/// plain "latest meta" scan would return the parent's record and leak the
/// parent's identity into the child's compact segments.
///
/// This decides ownership from the file contents only; it does not repair a
/// head that was already written with a foreign id. Such a container keeps
/// resolving to the foreign thread until the stale segments are replaced.
async fn read_own_session_meta_line(path: &Path) -> std::io::Result<SessionMetaLine> {
    let path = if path.is_dir() {
        resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path.as_path()).await?;
    let reader = tokio::io::BufReader::new(file);
    let mut lines = reader.lines();
    let mut own_id: Option<ThreadId> = None;
    let mut own_meta = None;
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) else {
            continue;
        };
        if let RolloutItem::SessionMeta(meta_line) = rollout_line.item {
            let id = meta_line.meta.id;
            let own = *own_id.get_or_insert(id);
            if id == own {
                own_meta = Some(meta_line);
            }
        }
    }
    own_meta.ok_or_else(|| {
        IoError::other(format!(
            "rollout at {} does not contain session metadata",
            path.display()
        ))
    })
}

// Per-thread observation of the narrow metadata scan's classification counters.
//
// Thread-local so parallel tests scanning different rollouts cannot overwrite
// each other's values. The production build has no counter at all.
#[cfg(test)]
thread_local! {
    static NARROW_METADATA_SCAN_COUNTS: std::cell::RefCell<(usize, usize)> =
        const { std::cell::RefCell::new((0, 0)) };
}

/// Returns `(skipped_other_types, typed_decode_attempts)` from the most recent
/// narrow metadata scan on this thread.
#[cfg(test)]
pub(crate) fn last_narrow_metadata_scan_counts() -> (usize, usize) {
    NARROW_METADATA_SCAN_COUNTS.with(|counts| *counts.borrow())
}

fn precompute_log_file_info(
    config: &impl RolloutConfigView,
    conversation_id: ThreadId,
    root_agent_role: Option<&str>,
    root_agent_path: Option<&str>,
) -> std::io::Result<LogFileInfo> {
    // Resolve ~/.morpheus/sessions path. Each thread gets one directory directly
    // under the sessions root; there is no date hierarchy.
    let timestamp = OffsetDateTime::now_local()
        .map_err(|e| IoError::other(format!("failed to get local time: {e}")))?;
    let mut dir = config.codex_home().to_path_buf();
    dir.push(SESSIONS_SUBDIR);

    let path =
        layout::new_session_base_path(&dir, conversation_id, root_agent_role, root_agent_path);

    Ok(LogFileInfo {
        path,
        conversation_id,
        timestamp,
    })
}

fn open_log_file(path: &Path) -> std::io::Result<File> {
    let Some(parent) = path.parent() else {
        return Err(IoError::other(format!(
            "rollout path has no parent: {}",
            path.display()
        )));
    };
    fs::create_dir_all(parent)?;
    std::fs::OpenOptions::new()
        .append(true)
        .create(true)
        .open(path)
}

/// Mutable state owned by the background rollout writer.
///
/// Items are first appended to `pending_items`; persist/flush/shutdown remove each item from that
/// queue only after it is written successfully. I/O failures drop the file handle but keep the
/// unwritten suffix so the next barrier can reopen the file and retry.
struct RolloutWriterState {
    writer: Option<JsonlWriter>,
    deferred_log_file_info: Option<LogFileInfo>,
    pending_items: Vec<RolloutItem>,
    meta: Option<SessionMeta>,
    /// Pre-collected git snapshot for the first `session_meta` write.
    ///
    /// * `None` — no snapshot was provided; collect git on first write
    ///   (legacy behavior).
    /// * `Some(Some(git))` — write this git verbatim.
    /// * `Some(None)` — the caller already determined there is no git; write
    ///   `git: None` without invoking git.
    initial_git: Option<Option<ProtocolGitInfo>>,
    cwd: PathBuf,
    rollout_path: PathBuf,
    current_rollout_path: Arc<Mutex<PathBuf>>,
    segment_chain: SegmentChain,
    pending_segment: Option<PendingSegment>,
    last_logged_error: Option<String>,
    writer_task: Arc<RolloutWriterTask>,
}

impl RolloutWriterState {
    fn new(
        file: Option<tokio::fs::File>,
        deferred_log_file_info: Option<LogFileInfo>,
        meta: Option<SessionMeta>,
        cwd: PathBuf,
        rollout_path: PathBuf,
        current_rollout_path: Arc<Mutex<PathBuf>>,
        segment_chain: SegmentChain,
        writer_task: Arc<RolloutWriterTask>,
    ) -> Self {
        Self {
            writer: file.map(JsonlWriter::new),
            deferred_log_file_info,
            pending_items: Vec::new(),
            meta,
            initial_git: None,
            cwd,
            rollout_path,
            current_rollout_path,
            segment_chain,
            pending_segment: None,
            last_logged_error: None,
            writer_task,
        }
    }

    fn add_items(&mut self, items: Vec<RolloutItem>) {
        self.pending_items.extend(items);
    }

    async fn flush_if_materialized(&mut self) {
        if self.is_deferred() {
            return;
        }
        if let Err(err) = self.flush().await {
            self.enter_recovery_mode(&err);
        }
    }

    async fn persist(&mut self) -> std::io::Result<()> {
        self.write_pending_with_recovery("persist").await
    }

    async fn flush(&mut self) -> std::io::Result<()> {
        if self.is_deferred() && self.pending_items.is_empty() {
            return Ok(());
        }
        self.write_pending_with_recovery("flush").await
    }

    async fn shutdown(&mut self) -> std::io::Result<()> {
        if self.is_deferred() && self.pending_items.is_empty() {
            return Ok(());
        }
        self.write_pending_with_recovery("shutdown").await
    }

    async fn write_pending_with_recovery(&mut self, operation: &str) -> std::io::Result<()> {
        match self.write_pending_once().await {
            Ok(()) => {
                self.last_logged_error = None;
                Ok(())
            }
            Err(first_err) => {
                self.enter_recovery_mode(&first_err);
                warn!("failed to {operation} rollout writer; reopening and retrying: {first_err}");
                match self.write_pending_once().await {
                    Ok(()) => {
                        self.last_logged_error = None;
                        Ok(())
                    }
                    Err(second_err) => {
                        self.enter_recovery_mode(&second_err);
                        warn!(
                            "retrying rollout writer {operation} failed; first error: \
                             {first_err}; final error: {second_err}"
                        );
                        Err(second_err)
                    }
                }
            }
        }
    }

    fn is_deferred(&self) -> bool {
        self.writer.is_none() && self.deferred_log_file_info.is_some()
    }

    fn enter_recovery_mode(&mut self, err: &IoError) {
        let message = err.to_string();
        if self.last_logged_error.as_ref() != Some(&message) {
            error!(
                "rollout writer failed for {}; buffered rollout items will be retried: {err}",
                self.rollout_path.display()
            );
        }
        self.last_logged_error = Some(message);
        self.writer = None;
        self.writer_task.advance_generation();
    }

    async fn ensure_writer_open(&mut self) -> std::io::Result<()> {
        if self.writer.is_some() {
            return Ok(());
        }

        let deferred = self.deferred_log_file_info.is_some();
        let path = self
            .deferred_log_file_info
            .as_ref()
            .map(|info| info.path.as_path())
            .unwrap_or(self.rollout_path.as_path());
        let file = open_log_file(path)?;
        self.writer = Some(JsonlWriter::new(tokio::fs::File::from_std(file)));
        self.writer_task.advance_generation();
        // A newly created thread is segmented from birth: its directory always
        // carries a manifest describing the single base segment. Write it after
        // the segment file exists, so a crash in between leaves a readable
        // directory instead of a manifest pointing at a missing segment. Resumed
        // threads are left alone, so legacy `rollout.jsonl` directories without
        // a manifest keep working and are only upgraded when they compact.
        if deferred {
            let manifest_result = self.segment_chain.to_manifest();
            let persist_result = match manifest_result {
                Ok(manifest) => {
                    persist_segment_manifest(self.segment_chain.manifest_path.as_path(), &manifest)
                        .await
                }
                Err(err) => Err(err),
            };
            if let Err(err) = persist_result {
                // Drop the handle and keep `deferred_log_file_info` so the next
                // write retries the manifest instead of caching a failure.
                self.writer = None;
                return Err(err);
            }
        }
        self.deferred_log_file_info = None;
        Ok(())
    }

    async fn write_session_meta_if_needed(&mut self) -> std::io::Result<()> {
        let Some(session_meta) = self.meta.as_ref().cloned() else {
            return Ok(());
        };
        // Reuse the seeded snapshot on the first `session_meta` write. Clear it
        // only after the write succeeds, so an I/O failure that retries the same
        // first write still reuses the snapshot instead of re-collecting git.
        // Any later segment write (which reuses the stored meta) falls back to
        // collecting git, matching the prior behavior for new segments.
        let initial_git = self.initial_git.clone();
        write_session_meta(self.writer.as_mut(), session_meta, &self.cwd, initial_git).await?;
        self.initial_git = None;
        self.meta = None;
        Ok(())
    }

    async fn prepare_segment_for_compaction(&mut self) -> std::io::Result<()> {
        if self.pending_segment.is_some() {
            self.ensure_writer_open().await?;
            return Ok(());
        }
        self.ensure_writer_open().await?;
        if let Some(writer) = self.writer.as_mut() {
            writer.file.flush().await?;
        }

        let current_path = self
            .segment_chain
            .head()
            .map(Path::to_path_buf)
            .unwrap_or_else(|| self.rollout_path.clone());
        // A new segment must carry *this* thread's metadata. Forked rollouts
        // start with the child's meta (with `forked_from_id`) followed by a copy
        // of the parent's meta, so a plain "latest meta" scan would inherit the
        // parent's identity. Read the owning thread's record instead.
        let session_meta = read_own_session_meta_line(current_path.as_path())
            .await
            .or_else(|_| {
                self.meta
                    .as_ref()
                    .cloned()
                    .map(|meta| SessionMetaLine { meta, git: None })
                    .ok_or_else(|| {
                        IoError::other(format!(
                            "failed to read session metadata before segmenting {}",
                            current_path.display()
                        ))
                    })
            })?;

        let next_path = self.segment_chain.next_segment_path()?;
        let file = open_log_file(next_path.as_path())?;
        self.writer = Some(JsonlWriter::new(tokio::fs::File::from_std(file)));
        self.writer_task.advance_generation();
        write_session_meta_line(self.writer.as_mut(), session_meta).await?;
        self.meta = None;

        self.rollout_path = next_path.clone();
        self.pending_segment = Some(PendingSegment {
            path: next_path,
            compact_written: false,
            summary_written: false,
        });
        Ok(())
    }

    async fn finalize_pending_segment_after_compaction(&mut self) -> std::io::Result<()> {
        let Some(pending_segment) = self.pending_segment.as_ref() else {
            return Ok(());
        };
        if !pending_segment.compact_written || !pending_segment.summary_written {
            return Ok(());
        }
        let path = pending_segment.path.clone();
        let mut next_chain = self.segment_chain.clone();
        let manifest = next_chain.push_segment(path.clone())?;
        persist_segment_manifest(self.segment_chain.manifest_path.as_path(), &manifest).await?;
        self.segment_chain = next_chain;
        *self
            .current_rollout_path
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = path.clone();
        self.rollout_path = path;
        self.pending_segment = None;
        Ok(())
    }

    async fn write_pending_once(&mut self) -> std::io::Result<()> {
        self.ensure_writer_open().await?;
        self.write_session_meta_if_needed().await?;

        self.write_pending_items_once().await?;

        if let Some(writer) = self.writer.as_mut() {
            writer.file.flush().await?;
        }
        Ok(())
    }

    async fn write_pending_items_once(&mut self) -> std::io::Result<()> {
        let mut written_count = 0usize;
        let mut write_result = Ok(());
        while written_count < self.pending_items.len() {
            if !matches!(
                &self.pending_items[written_count],
                RolloutItem::Compacted(_)
            ) {
                let (pending_items, writer) = (&self.pending_items, &mut self.writer);
                let Some(writer) = writer.as_mut() else {
                    return Err(IoError::other("rollout writer is not open"));
                };
                if let Err(err) = writer
                    .write_rollout_item(&pending_items[written_count])
                    .await
                {
                    write_result = Err(err);
                    break;
                }
                written_count += 1;
                continue;
            }

            let item = self.pending_items[written_count].clone();
            let compacted_item = match &item {
                RolloutItem::Compacted(compacted) => Some(compacted.clone()),
                _ => None,
            };
            let item_starts_segment = compacted_item.is_some();
            if item_starts_segment {
                // A compact segment is not published as the durable head until every
                // following item in the same append batch has been written. If another
                // compact starts in the same buffered batch, the previous checkpoint is
                // complete at this boundary and can be finalized before opening the next.
                if let Err(err) = self.finalize_pending_segment_after_compaction().await {
                    write_result = Err(err);
                    break;
                }
                // A failure here must still drain the prefix that already reached
                // the old segment: the recovery path retries write_pending_once
                // immediately, and leaving written items in pending_items would
                // write them a second time.
                if let Err(err) = self.prepare_segment_for_compaction().await {
                    write_result = Err(err);
                    break;
                }
            }
            let Some(writer) = self.writer.as_mut() else {
                write_result = Err(IoError::other("rollout writer is not open"));
                break;
            };
            let compact_already_written = item_starts_segment
                && self
                    .pending_segment
                    .as_ref()
                    .is_some_and(|segment| segment.compact_written);
            if !compact_already_written {
                if let Err(err) = writer.write_rollout_item(&item).await {
                    write_result = Err(err);
                    break;
                }
                if item_starts_segment && let Some(segment) = self.pending_segment.as_mut() {
                    segment.compact_written = true;
                }
            }
            if let Some(compacted) = compacted_item {
                if let Some(summary_item) = compact_summary_response_item(&compacted) {
                    let summary_already_written = self
                        .pending_segment
                        .as_ref()
                        .is_some_and(|segment| segment.summary_written);
                    if !summary_already_written {
                        if let Err(err) = writer.write_rollout_item(&summary_item).await {
                            write_result = Err(err);
                            break;
                        }
                    }
                }
                if let Some(segment) = self.pending_segment.as_mut() {
                    segment.summary_written = true;
                }
            }
            written_count += 1;
        }

        if written_count > 0 {
            self.pending_items.drain(..written_count);
        }

        if write_result.is_ok() {
            write_result = self.finalize_pending_segment_after_compaction().await;
        }

        write_result
    }
}

fn compact_summary_response_item(compacted: &CompactedItem) -> Option<RolloutItem> {
    if compacted.message.trim().is_empty() {
        return None;
    }
    Some(RolloutItem::ResponseItem(compacted.clone().into()))
}

async fn rollout_writer(
    file: Option<tokio::fs::File>,
    deferred_log_file_info: Option<LogFileInfo>,
    mut rx: mpsc::Receiver<RolloutCmd>,
    meta: Option<SessionMeta>,
    cwd: PathBuf,
    rollout_path: PathBuf,
    current_rollout_path: Arc<Mutex<PathBuf>>,
    segment_chain: SegmentChain,
    writer_task: Arc<RolloutWriterTask>,
) -> std::io::Result<()> {
    let mut state = RolloutWriterState::new(
        file,
        deferred_log_file_info,
        meta,
        cwd,
        rollout_path,
        current_rollout_path,
        segment_chain,
        writer_task,
    );

    // Process rollout commands
    while let Some(cmd) = rx.recv().await {
        match cmd {
            RolloutCmd::AddItems(items) => {
                state.add_items(items);
                state.flush_if_materialized().await;
            }
            RolloutCmd::SetInitialGit(git) => {
                // Record the caller-provided snapshot so the first `session_meta`
                // write reuses it instead of collecting git again.
                state.initial_git = Some(git);
            }
            RolloutCmd::Persist { ack } => {
                let _ = ack.send(state.persist().await);
            }
            RolloutCmd::Flush { ack } => {
                let _ = ack.send(state.flush().await);
            }
            RolloutCmd::Shutdown { ack } => match state.shutdown().await {
                Ok(()) => {
                    let _ = ack.send(Ok(()));
                    break;
                }
                Err(err) => {
                    let _ = ack.send(Err(err));
                }
            },
        }
    }

    Ok(())
}

async fn write_session_meta(
    writer: Option<&mut JsonlWriter>,
    session_meta: SessionMeta,
    cwd: &Path,
    initial_git: Option<Option<ProtocolGitInfo>>,
) -> std::io::Result<()> {
    // Three-state: a provided snapshot (some/none) is written verbatim; only an
    // absent snapshot falls back to collecting git here, preserving the legacy
    // default for any caller that never supplied one.
    let git_info = match initial_git {
        Some(snapshot) => snapshot,
        None => {
            if get_git_repo_root(cwd).is_some() {
                collect_git_info(cwd).await.map(|info| ProtocolGitInfo {
                    commit_hash: info.commit_hash,
                    branch: info.branch,
                    repository_url: info.repository_url,
                })
            } else {
                None
            }
        }
    };
    let session_meta_line = SessionMetaLine {
        meta: session_meta,
        git: git_info,
    };

    let rollout_item = RolloutItem::SessionMeta(session_meta_line);
    write_rollout_item_if_writer(writer, &rollout_item).await
}

async fn write_session_meta_line(
    writer: Option<&mut JsonlWriter>,
    session_meta_line: SessionMetaLine,
) -> std::io::Result<()> {
    let rollout_item = RolloutItem::SessionMeta(session_meta_line);
    write_rollout_item_if_writer(writer, &rollout_item).await
}

async fn write_rollout_item_if_writer(
    writer: Option<&mut JsonlWriter>,
    rollout_item: &RolloutItem,
) -> std::io::Result<()> {
    if let Some(writer) = writer {
        writer.write_rollout_item(rollout_item).await?;
    }
    Ok(())
}

/// Whether `item` is a retired/unmodeled item that must never reach history,
/// projections, or the disk.
///
/// Two shapes qualify:
/// - the catch-all produced by reading a retired/unmodeled turn item type
///   (`TurnItem::Skipped`), which serializes to `{"type":"Skipped"}` — no
///   reader models that; and
/// - the legacy review-mode markers (`EnteredReviewMode`/`ExitedReviewMode`)
///   from the removed native `/review` feature. Their typed payloads are gone,
///   so they are read-only `serde_json::Value` compatibility variants that
///   cannot be serialized back.
fn is_skipped_rollout_item(item: &RolloutItem) -> bool {
    matches!(
        item,
        RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemCompleted(event))
            if matches!(event.item, protocol::items::TurnItem::Skipped)
    ) || matches!(
        item,
        RolloutItem::EventMsg(protocol::protocol::EventMsg::ItemStarted(event))
            if matches!(event.item, protocol::items::TurnItem::Skipped)
    ) || matches!(
        item,
        RolloutItem::EventMsg(
            protocol::protocol::EventMsg::EnteredReviewMode(_)
                | protocol::protocol::EventMsg::ExitedReviewMode(_)
        )
    )
}

/// Append one already-filtered rollout item to an existing rollout JSONL file.
///
/// This is for metadata updates to unloaded threads. Live sessions should use
/// `RolloutRecorder::record_canonical_items` so rollout writes remain ordered
/// with the rest of the session stream.
pub async fn append_rollout_item_to_path(
    rollout_path: &Path,
    item: &RolloutItem,
) -> std::io::Result<()> {
    // A catch-all item is dropped on write; do not create a file for it.
    if is_skipped_rollout_item(item) {
        return Ok(());
    }
    let rollout_path = if rollout_path.is_dir() {
        resolve_current_segment_path(rollout_path).await?
    } else {
        rollout_path.to_path_buf()
    };
    let file = tokio::fs::OpenOptions::new()
        .append(true)
        .open(rollout_path)
        .await?;
    let mut writer = JsonlWriter::new(file);
    writer.write_rollout_item(item).await
}

struct JsonlWriter {
    file: tokio::fs::File,
    /// Write-side mirror of the read path's `TurnContextDedupState`.
    ///
    /// The reader shrinks a repeated `init_context_snapshot` after parsing it;
    /// this shrinks it before serializing, so the payload never reaches the
    /// file. The rule is the reader's rule exactly (see `TurnContextDedupState`):
    /// shrink only when the whole `(prepared, assembly)` pair is byte-identical
    /// to the last full record of the same prepared id, which keeps the nearest
    /// earlier full record available for backward resolution.
    ///
    /// Scoped to one open file handle on purpose. A new segment, a reopened
    /// file after an I/O failure, and `append_rollout_item_to_path` all start
    /// with an empty baseline, so the first record of each file is always
    /// written in full. That is what makes backward resolution safe: it never
    /// has to look across a file boundary.
    turn_context_dedup: TurnContextWriteDedup,
}

impl JsonlWriter {
    /// A writer always starts with an empty dedup baseline: a fresh file (or a
    /// fresh segment) must begin with a full record.
    fn new(file: tokio::fs::File) -> Self {
        Self {
            file,
            turn_context_dedup: TurnContextWriteDedup::default(),
        }
    }
}

/// How many distinct prepared display ids keep a write-side baseline.
///
/// A turn normally reuses one prepared id, and a compaction checkpoint writes a
/// second one, so a handful of slots covers realistic interleaving. The cap
/// matters because each slot holds a full `sections` copy for as long as the
/// writer lives: without it, a long session with many compactions would keep one
/// ~1-2MB payload per prepared id resident. Evicting is always safe; the only
/// consequence is that the next record for an evicted id is written in full.
const WRITE_DEDUP_BASELINE_IDS: usize = 4;

/// Last full `(prepared, assembly)` pair written per prepared display id.
///
/// Only full records are recorded: a shrunk record owns no payload, so it must
/// never replace the baseline.
#[derive(Default)]
struct TurnContextWriteDedup {
    last_by_id: std::collections::HashMap<String, SnapshotPair>,
    /// Insertion order of `last_by_id`, used to evict the oldest id.
    order: std::collections::VecDeque<String>,
}

impl TurnContextWriteDedup {
    /// The identity-only copy to persist when this turn repeats the baseline.
    ///
    /// Returns `None` for every record that must be written in full: legacy
    /// text-only snapshots (no prepared item), the first record of an id, and
    /// any content change. The returned value has the same shape the read path's
    /// `shrink_if_repeated` produces for the same input: it skips that function's
    /// `sections.is_empty()` early return because clearing an already-empty vec is
    /// a no-op and `record_full_write` already excludes empty records.
    ///
    /// Built field by field so the repeated ~1-2MB payload is never cloned: a
    /// `context.clone()` would allocate it only to clear it again.
    fn shrink_for_write(
        &self,
        context: &protocol::protocol::TurnContextItem,
    ) -> Option<protocol::protocol::TurnContextItem> {
        let snapshot = context.init_context_snapshot.as_ref()?;
        let prepared = snapshot.prepared_display_item.as_ref()?;
        let repeated = self
            .last_by_id
            .get(&prepared.id)
            .is_some_and(|previous| previous.0 == *prepared && previous.1 == snapshot.assembly);
        if !repeated {
            return None;
        }
        Some(protocol::protocol::TurnContextItem {
            turn_id: context.turn_id.clone(),
            trace_id: context.trace_id.clone(),
            cwd: context.cwd.clone(),
            current_date: context.current_date.clone(),
            timezone: context.timezone.clone(),
            approval_policy: context.approval_policy,
            sandbox_policy: context.sandbox_policy.clone(),
            permission_profile: context.permission_profile.clone(),
            network: context.network.clone(),
            file_system_sandbox_policy: context.file_system_sandbox_policy.clone(),
            model: context.model.clone(),
            personality: context.personality,
            collaboration_mode: context.collaboration_mode.clone(),
            effort: context.effort.clone(),
            summary: context.summary,
            user_instructions: context.user_instructions.clone(),
            developer_instructions: context.developer_instructions.clone(),
            // `developer_sections`/`contextual_user_sections` always survive:
            // the legacy upgrade path reads them.
            init_context_snapshot: Some(protocol::protocol::InitContextSnapshot {
                developer_sections: snapshot.developer_sections.clone(),
                contextual_user_sections: snapshot.contextual_user_sections.clone(),
                prepared_display_item: Some(protocol::items::InjectedContextItem {
                    id: prepared.id.clone(),
                    kind: prepared.kind.clone(),
                    injection_reason: prepared.injection_reason.clone(),
                    title: prepared.title.clone(),
                    preview: prepared.preview.clone(),
                    sections: Vec::new(),
                }),
                assembly: snapshot.assembly.as_ref().map(|assembly| {
                    protocol::protocol::InjectedContextEnvelope {
                        id: assembly.id.clone(),
                        injection_reason: assembly.injection_reason.clone(),
                        sections: Vec::new(),
                    }
                }),
            }),
            final_output_json_schema: context.final_output_json_schema.clone(),
            truncation_policy: context.truncation_policy,
        })
    }

    /// Record the baseline a full write establishes.
    ///
    /// Called only after the line reached the file, so a failed write never
    /// advances it. Legacy snapshots and already-identity-only records are
    /// ignored; neither can serve as a payload source for backward resolution.
    fn record_full_write(&mut self, context: &protocol::protocol::TurnContextItem) {
        let Some(snapshot) = context.init_context_snapshot.as_ref() else {
            return;
        };
        let Some(prepared) = snapshot.prepared_display_item.as_ref() else {
            return;
        };
        if prepared.sections.is_empty() {
            return;
        }
        let id = prepared.id.clone();
        if !self.last_by_id.contains_key(&id) {
            self.order.push_back(id.clone());
            while self.order.len() > WRITE_DEDUP_BASELINE_IDS {
                if let Some(evicted) = self.order.pop_front() {
                    self.last_by_id.remove(&evicted);
                }
            }
        }
        self.last_by_id
            .insert(id, (prepared.clone(), snapshot.assembly.clone()));
    }
}

#[derive(serde::Serialize)]
struct RolloutLineRef<'a> {
    timestamp: String,
    #[serde(flatten)]
    item: &'a RolloutItem,
}

impl JsonlWriter {
    async fn write_rollout_item(&mut self, rollout_item: &RolloutItem) -> std::io::Result<()> {
        // Never persist a catch-all item. `TurnItem::Skipped` is produced when
        // reading a retired/unmodeled item type (e.g. `ConversationArtifact`);
        // serde would serialize it as `{"type":"Skipped"}`, which is not a
        // valid rollout item. Dropping it here keeps reads backward compatible
        // while guaranteeing no such line is ever written (e.g. when a fork
        // replays a history that contains one).
        if is_skipped_rollout_item(rollout_item) {
            return Ok(());
        }
        // Compute the projected copy before borrowing `self` mutably for the
        // write. A repeated turn serializes identity-only; every other item is
        // written verbatim, so the borrow avoids cloning those entirely.
        let deduped = match rollout_item {
            RolloutItem::TurnContext(context) => self.turn_context_dedup.shrink_for_write(context),
            _ => None,
        };
        // Move the projected item in; it is already owned, so this costs no
        // second deep clone.
        let wrote_full_record = deduped.is_none();
        let projected;
        let item_to_write = match deduped {
            Some(context) => {
                projected = RolloutItem::TurnContext(context);
                &projected
            }
            None => rollout_item,
        };

        let timestamp_format: &[FormatItem] = format_description!(
            "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
        );
        let timestamp = OffsetDateTime::now_utc()
            .format(timestamp_format)
            .map_err(|e| IoError::other(format!("failed to format timestamp: {e}")))?;

        let line = RolloutLineRef {
            timestamp,
            item: item_to_write,
        };
        self.write_line(&line).await?;
        // Only a line that reached the file may become the dedup baseline.
        if wrote_full_record && let RolloutItem::TurnContext(context) = rollout_item {
            self.turn_context_dedup.record_full_write(context);
        }
        Ok(())
    }
    async fn write_line(&mut self, item: &impl serde::Serialize) -> std::io::Result<()> {
        let mut json = serde_json::to_string(item)?;
        json.push('\n');
        self.file.write_all(json.as_bytes()).await?;
        self.file.flush().await?;
        Ok(())
    }
}

impl From<state_api::ThreadsPage> for ThreadsPage {
    fn from(db_page: state_api::ThreadsPage) -> Self {
        let items = db_page
            .items
            .into_iter()
            .map(thread_item_from_state_metadata)
            .collect();
        Self {
            items,
            next_cursor: db_page.next_anchor.map(Into::into),
            num_scanned_files: db_page.num_scanned_rows,
            reached_scan_cap: false,
        }
    }
}

fn thread_item_from_state_metadata(item: state_api::ThreadMetadata) -> ThreadItem {
    let title = item.initialized_title();
    ThreadItem {
        path: item.rollout_path,
        thread_id: Some(item.id),
        forked_from_id: None,
        first_user_message: item.first_user_message,
        preview: item.preview,
        title,
        cwd: Some(item.cwd),
        git_branch: item.git_branch,
        git_sha: item.git_sha,
        git_origin_url: item.git_origin_url,
        source: Some(
            serde_json::from_str(item.source.as_str())
                .or_else(|_| serde_json::from_value(Value::String(item.source)))
                .unwrap_or(SessionSource::Unknown),
        ),
        thread_source: item.thread_source,
        root_thread_mode: item.root_thread_mode,
        system_thread: item.system_thread,
        agent_nickname: item.agent_nickname,
        agent_role: item.agent_role,
        agent_path: None,
        thread_status: item.thread_status,
        model_provider: Some(item.model_provider),
        cli_version: Some(item.cli_version),
        created_at: Some(item.created_at.to_rfc3339_opts(SecondsFormat::Secs, true)),
        updated_at: Some(item.updated_at.to_rfc3339_opts(SecondsFormat::Millis, true)),
    }
}

#[cfg(test)]
#[path = "recorder_tests.rs"]
mod tests;
