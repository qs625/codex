#![allow(warnings, clippy::all)]

use async_trait::async_trait;
use codex_utils_path as path_utils;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::num::NonZero;
use std::ops::ControlFlow;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::OnceLock;
use time::OffsetDateTime;
use time::PrimitiveDateTime;
use time::format_description::FormatItem;
use time::format_description::well_known::Rfc3339;
use time::macros::format_description;
use uuid::Uuid;

use super::ARCHIVED_SESSIONS_SUBDIR;
use super::SESSIONS_SUBDIR;
use super::layout;
use crate::rollout_protocol::EventMsg;
use crate::state_db;
use codex_file_search as file_search;
use protocol::ThreadId;
use protocol::protocol::RolloutItem;
use protocol::protocol::RolloutLine;
use protocol::protocol::SessionMetaLine;
use protocol::protocol::SessionSource;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSource;
use protocol::protocol::USER_MESSAGE_BEGIN;

/// Returned page of thread (thread) summaries.
#[derive(Debug, Default, PartialEq)]
pub struct ThreadsPage {
    /// Thread summaries ordered newest first.
    pub items: Vec<ThreadItem>,
    /// Opaque pagination token to resume after the last item, or `None` if end.
    pub next_cursor: Option<Cursor>,
    /// Total number of files touched while scanning this request.
    pub num_scanned_files: usize,
    /// True if a hard scan cap was hit; consider resuming with `next_cursor`.
    pub reached_scan_cap: bool,
}

/// Summary information for a thread rollout file.
#[derive(Debug, PartialEq, Default)]
pub struct ThreadItem {
    /// Absolute path to the rollout file.
    pub path: PathBuf,
    /// Thread ID from session metadata.
    pub thread_id: Option<ThreadId>,
    /// First user message captured for this thread, if any.
    pub first_user_message: Option<String>,
    /// Best available user-facing preview for discovery and list display.
    pub preview: Option<String>,
    /// Durable user-facing title from state metadata, when initialized.
    pub title: Option<String>,
    /// Working directory from session metadata.
    pub cwd: Option<PathBuf>,
    /// Git branch from session metadata.
    pub git_branch: Option<String>,
    /// Git commit SHA from session metadata.
    pub git_sha: Option<String>,
    /// Git origin URL from session metadata.
    pub git_origin_url: Option<String>,
    /// Session source from session metadata.
    pub source: Option<SessionSource>,
    /// Thread source classification from session metadata.
    pub thread_source: Option<ThreadSource>,
    /// Product-level identity mode from session metadata.
    pub root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    /// Random unique nickname from session metadata for AgentControl-spawned sub-agents.
    pub agent_nickname: Option<String>,
    /// Role (agent_role) from session metadata for AgentControl-spawned sub-agents.
    pub agent_role: Option<String>,
    /// Canonical path from session metadata for thread-spawned sub-agents.
    pub agent_path: Option<String>,
    /// Persisted lifecycle status from state DB metadata, when available.
    pub thread_status: Option<ThreadLifecycleStatus>,
    /// Model provider from session metadata.
    pub model_provider: Option<String>,
    /// CLI version from session metadata.
    pub cli_version: Option<String>,
    /// RFC3339 timestamp string for when the session was created, if available.
    /// created_at comes from the filename timestamp with second precision.
    pub created_at: Option<String>,
    /// RFC3339 timestamp string for the most recent update (from file mtime).
    pub updated_at: Option<String>,
}

#[allow(dead_code)]
#[deprecated(note = "use ThreadItem")]
pub type ConversationItem = ThreadItem;
#[allow(dead_code)]
#[deprecated(note = "use ThreadsPage")]
pub type ConversationsPage = ThreadsPage;

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(crate) struct HeadTailSummary {
    saw_session_meta: bool,
    thread_id: Option<ThreadId>,
    first_user_message: Option<String>,
    preview: Option<String>,
    cwd: Option<PathBuf>,
    git_branch: Option<String>,
    git_sha: Option<String>,
    git_origin_url: Option<String>,
    source: Option<SessionSource>,
    thread_source: Option<ThreadSource>,
    root_thread_mode: Option<protocol::protocol::RootThreadMode>,
    agent_nickname: Option<String>,
    agent_role: Option<String>,
    agent_path: Option<String>,
    model_provider: Option<String>,
    cli_version: Option<String>,
    created_at: Option<String>,
    updated_at: Option<String>,
}

#[cfg(test)]
impl HeadTailSummary {
    pub(crate) fn source_for_test(&self) -> Option<&SessionSource> {
        self.source.as_ref()
    }

    pub(crate) fn preview_for_test(&self) -> Option<&str> {
        self.preview.as_deref()
    }

    pub(crate) fn first_user_message_for_test(&self) -> Option<&str> {
        self.first_user_message.as_deref()
    }
}

#[derive(Default)]
pub(crate) struct HeadSummaryAccumulator {
    summary: HeadTailSummary,
    lines_scanned: usize,
    opaque_lines: usize,
    /// Set when a scan filter proved the file will be discarded after the
    /// `session_meta` line, so the reader stopped early.
    filtered_out: bool,
}

impl HeadSummaryAccumulator {
    pub(crate) fn wants_more(&self) -> bool {
        if self.filtered_out {
            return false;
        }
        if self.summary.saw_session_meta
            && self.summary.preview.is_some()
            && self.summary.first_user_message.is_some()
        {
            return false;
        }
        self.lines_scanned < HEAD_RECORD_LIMIT
            || (self.summary.saw_session_meta
                && (self.summary.preview.is_none() || self.summary.first_user_message.is_none())
                && self.lines_scanned < HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT)
    }

    pub(crate) fn observe_nonempty_line(&mut self, rollout_line: Option<&RolloutLine>) {
        if !self.wants_more() {
            return;
        }
        self.lines_scanned = self.lines_scanned.saturating_add(1);
        let Some(rollout_line) = rollout_line else {
            return;
        };
        match &rollout_line.item {
            RolloutItem::SessionMeta(session_meta_line) => {
                if !self.summary.saw_session_meta {
                    self.summary.source = Some(session_meta_line.meta.source.clone());
                    self.summary.thread_source = session_meta_line.meta.thread_source;
                    self.summary.root_thread_mode = session_meta_line.meta.root_thread_mode;
                    self.summary.agent_nickname = session_meta_line.meta.agent_nickname.clone();
                    self.summary.agent_role = session_meta_line.meta.agent_role.clone();
                    self.summary.agent_path = session_meta_line.meta.agent_path.clone();
                    self.summary.model_provider = session_meta_line.meta.model_provider.clone();
                    self.summary.thread_id = Some(session_meta_line.meta.id);
                    self.summary.cwd = Some(session_meta_line.meta.cwd.clone());
                    self.summary.git_branch = session_meta_line
                        .git
                        .as_ref()
                        .and_then(|git| git.branch.clone());
                    self.summary.git_sha = session_meta_line
                        .git
                        .as_ref()
                        .and_then(|git| git.commit_hash.as_ref().map(|sha| sha.0.clone()));
                    self.summary.git_origin_url = session_meta_line
                        .git
                        .as_ref()
                        .and_then(|git| git.repository_url.clone());
                    self.summary.cli_version = Some(session_meta_line.meta.cli_version.clone());
                    self.summary.created_at = Some(session_meta_line.meta.timestamp.clone());
                    self.summary.saw_session_meta = true;
                }
            }
            RolloutItem::ResponseItem(_) => {
                if self.summary.created_at.is_none() {
                    self.summary.created_at = Some(rollout_line.timestamp.clone());
                }
            }
            RolloutItem::TurnContext(_) | RolloutItem::Compacted(_) => {}
            RolloutItem::EventMsg(event) => {
                if let Some(preview) = event_msg_preview(event) {
                    if self.summary.preview.is_none() {
                        self.summary.preview = Some(preview.clone());
                    }
                    if matches!(event, EventMsg::UserMessage(_))
                        && self.summary.first_user_message.is_none()
                    {
                        self.summary.first_user_message = Some(preview);
                    }
                }
            }
        }
    }

    /// Count a non-empty line that provably cannot change the summary, without decoding it.
    ///
    /// This keeps `lines_scanned` identical to the decoding path, so the scan window is unchanged.
    pub(crate) fn observe_opaque_line(&mut self) {
        if !self.wants_more() {
            return;
        }
        self.lines_scanned = self.lines_scanned.saturating_add(1);
        self.opaque_lines = self.opaque_lines.saturating_add(1);
    }

    /// Whether the summary still needs a `ResponseItem` timestamp.
    ///
    /// `created_at` is the only summary field a `ResponseItem` can set, and only while it is unset.
    pub(crate) fn needs_response_item_timestamp(&self) -> bool {
        self.summary.created_at.is_none()
    }

    /// Non-empty lines the optimized reader skipped without decoding them.
    #[cfg(test)]
    pub(crate) fn opaque_lines(&self) -> usize {
        self.opaque_lines
    }

    pub(crate) fn into_summary(self) -> HeadTailSummary {
        self.summary
    }

    pub(crate) fn summary(&self) -> &HeadTailSummary {
        &self.summary
    }

    /// Whether the scan was stopped early because a filter rejected the file.
    pub(crate) fn filtered_out(&self) -> bool {
        self.filtered_out
    }

    pub(crate) fn into_thread_item(
        self,
        path: PathBuf,
        updated_at: Option<String>,
    ) -> Option<ThreadItem> {
        thread_item_from_summary(path, self.summary, updated_at)
    }
}

/// Hard cap to bound worst‑case work per request.
const MAX_SCAN_FILES: usize = 10000;
const HEAD_RECORD_LIMIT: usize = 10;
const USER_EVENT_SCAN_LIMIT: usize = 200;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadSortKey {
    CreatedAt,
    UpdatedAt,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortDirection {
    Asc,
    Desc,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadListLayout {
    NestedByDate,
    Flat,
}

pub struct ThreadListConfig<'a> {
    pub allowed_sources: &'a [SessionSource],
    pub model_providers: Option<&'a [String]>,
    pub cwd_filters: Option<&'a [PathBuf]>,
    pub default_provider: &'a str,
    pub layout: ThreadListLayout,
}

/// Pagination cursor identifying the `(timestamp, thread id)` of the last item in a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cursor {
    ts: OffsetDateTime,
    id: Option<Uuid>,
}

impl Cursor {
    fn new(ts: OffsetDateTime) -> Self {
        Self { ts, id: None }
    }

    pub(crate) fn new_with_id(ts: OffsetDateTime, id: Uuid) -> Self {
        Self { ts, id: Some(id) }
    }

    pub(crate) fn timestamp(&self) -> OffsetDateTime {
        self.ts
    }

    pub(crate) fn id(&self) -> Option<Uuid> {
        self.id
    }
}

/// Keeps track of where a paginated listing left off. As the file scan goes newest -> oldest,
/// it ignores everything until it passes the last seen `(timestamp, thread id)` from the previous
/// page, then starts returning results after that. This makes paging stable even if new files show
/// up during pagination.
struct AnchorState {
    ts: OffsetDateTime,
    id: Option<Uuid>,
    passed: bool,
}

impl AnchorState {
    fn new(anchor: Option<Cursor>) -> Self {
        match anchor {
            Some(cursor) => Self {
                ts: cursor.ts,
                id: cursor.id,
                passed: false,
            },
            None => Self {
                ts: OffsetDateTime::UNIX_EPOCH,
                id: None,
                passed: true,
            },
        }
    }

    fn should_skip(&mut self, ts: OffsetDateTime, id: Uuid) -> bool {
        if self.passed {
            return false;
        }
        let passed_anchor = if let Some(anchor_id) = self.id {
            ts < self.ts || (ts == self.ts && id < anchor_id)
        } else {
            ts < self.ts
        };
        if passed_anchor {
            self.passed = true;
            false
        } else {
            true
        }
    }
}

/// Visitor interface to customize behavior when visiting each rollout file
/// in `walk_rollout_files`.
///
/// We need to apply different logic if we're ultimately going to be returning
/// threads ordered by created_at or updated_at.
#[async_trait]
trait RolloutFileVisitor {
    async fn visit(
        &mut self,
        ts: OffsetDateTime,
        id: Uuid,
        path: PathBuf,
        scanned: usize,
    ) -> ControlFlow<()>;
}

/// Collects thread items during directory traversal in created_at order,
/// applying pagination and filters inline.
struct FilesByCreatedAtVisitor<'a> {
    items: &'a mut Vec<ThreadItem>,
    page_size: usize,
    anchor_state: AnchorState,
    more_matches_available: bool,
    allowed_sources: &'a [SessionSource],
    provider_matcher: Option<&'a ProviderMatcher<'a>>,
    cwd_filters: Option<&'a [PathBuf]>,
}

#[async_trait]
impl<'a> RolloutFileVisitor for FilesByCreatedAtVisitor<'a> {
    async fn visit(
        &mut self,
        ts: OffsetDateTime,
        id: Uuid,
        path: PathBuf,
        scanned: usize,
    ) -> ControlFlow<()> {
        if scanned >= MAX_SCAN_FILES && self.items.len() >= self.page_size {
            self.more_matches_available = true;
            return ControlFlow::Break(());
        }
        if self.anchor_state.should_skip(ts, id) {
            return ControlFlow::Continue(());
        }
        if self.items.len() == self.page_size {
            self.more_matches_available = true;
            return ControlFlow::Break(());
        }
        let updated_at = file_modified_time(&path)
            .await
            .unwrap_or(None)
            .and_then(format_rfc3339);
        if let Some(item) = build_thread_item(
            path,
            self.allowed_sources,
            self.provider_matcher,
            self.cwd_filters,
            updated_at,
        )
        .await
        {
            self.items.push(item);
        }
        ControlFlow::Continue(())
    }
}

/// Collects lightweight file candidates (path + id + mtime).
/// Sorting after mtime happens after all files are collected.
struct FilesByUpdatedAtVisitor<'a> {
    candidates: &'a mut Vec<ThreadCandidate>,
}

#[async_trait]
impl<'a> RolloutFileVisitor for FilesByUpdatedAtVisitor<'a> {
    async fn visit(
        &mut self,
        _ts: OffsetDateTime,
        id: Uuid,
        path: PathBuf,
        _scanned: usize,
    ) -> ControlFlow<()> {
        let updated_at = file_modified_time(&path).await.unwrap_or(None);
        self.candidates.push(ThreadCandidate {
            path,
            id,
            updated_at,
        });
        ControlFlow::Continue(())
    }
}

impl serde::Serialize for Cursor {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        let ts_str = self
            .ts
            .format(&Rfc3339)
            .map_err(|e| serde::ser::Error::custom(format!("format error: {e}")))?;
        if let Some(id) = self.id {
            serializer.serialize_str(&format!("{ts_str}|{id}"))
        } else {
            serializer.serialize_str(&ts_str)
        }
    }
}

impl<'de> serde::Deserialize<'de> for Cursor {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        parse_cursor(&s).ok_or_else(|| serde::de::Error::custom("invalid cursor"))
    }
}

impl From<state::Anchor> for Cursor {
    fn from(anchor: state::Anchor) -> Self {
        let ts = anchor
            .ts
            .timestamp_nanos_opt()
            .and_then(|nanos| OffsetDateTime::from_unix_timestamp_nanos(nanos as i128).ok())
            .unwrap_or(OffsetDateTime::UNIX_EPOCH);
        let id = anchor
            .id
            .and_then(|id| Uuid::parse_str(id.to_string().as_str()).ok());
        Self { ts, id }
    }
}

/// Retrieve recorded thread file paths with token pagination. The returned `next_cursor`
/// can be supplied on the next call to resume after the last returned item, resilient to
/// concurrent new sessions being appended. Ordering is stable by the requested sort key
/// (timestamp desc).
pub async fn get_threads(
    codex_home: &Path,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    model_providers: Option<&[String]>,
    cwd_filters: Option<&[PathBuf]>,
    default_provider: &str,
) -> io::Result<ThreadsPage> {
    let root = codex_home.join(SESSIONS_SUBDIR);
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
            layout: ThreadListLayout::NestedByDate,
        },
    )
    .await
}

pub async fn get_threads_in_root(
    root: PathBuf,
    page_size: usize,
    cursor: Option<&Cursor>,
    sort_key: ThreadSortKey,
    config: ThreadListConfig<'_>,
) -> io::Result<ThreadsPage> {
    if !root.exists() {
        return Ok(ThreadsPage {
            items: Vec::new(),
            next_cursor: None,
            num_scanned_files: 0,
            reached_scan_cap: false,
        });
    }

    let anchor = cursor.cloned();

    let provider_matcher = config
        .model_providers
        .and_then(|filters| ProviderMatcher::new(filters, config.default_provider));

    let result = match config.layout {
        ThreadListLayout::NestedByDate => {
            traverse_directories_for_paths(
                root.clone(),
                page_size,
                anchor,
                sort_key,
                config.allowed_sources,
                provider_matcher.as_ref(),
                config.cwd_filters,
            )
            .await?
        }
        ThreadListLayout::Flat => {
            traverse_flat_paths(
                root.clone(),
                page_size,
                anchor,
                sort_key,
                config.allowed_sources,
                provider_matcher.as_ref(),
                config.cwd_filters,
            )
            .await?
        }
    };
    Ok(result)
}

/// Load thread file paths from disk using directory traversal.
///
/// Directory layout: `~/.morpheus/sessions/YYYY/MM/DD/rollout-YYYY-MM-DDThh-mm-ss-<uuid>.jsonl`
/// Returned newest (based on sort key) first.
async fn traverse_directories_for_paths(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    match sort_key {
        ThreadSortKey::CreatedAt => {
            traverse_directories_for_paths_created(
                root,
                page_size,
                anchor,
                allowed_sources,
                provider_matcher,
                cwd_filters,
            )
            .await
        }
        ThreadSortKey::UpdatedAt => {
            traverse_directories_for_paths_updated(
                root,
                page_size,
                anchor,
                allowed_sources,
                provider_matcher,
                cwd_filters,
            )
            .await
        }
    }
}

async fn traverse_flat_paths(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    sort_key: ThreadSortKey,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    match sort_key {
        ThreadSortKey::CreatedAt => {
            traverse_flat_paths_created(
                root,
                page_size,
                anchor,
                allowed_sources,
                provider_matcher,
                cwd_filters,
            )
            .await
        }
        ThreadSortKey::UpdatedAt => {
            traverse_flat_paths_updated(
                root,
                page_size,
                anchor,
                allowed_sources,
                provider_matcher,
                cwd_filters,
            )
            .await
        }
    }
}

/// Walk the rollout directory tree in reverse chronological order and
/// collect items until the page fills or the scan cap is hit.
///
/// Ordering comes from directory/filename sorting, so created_at is derived
/// from the filename timestamp. Pagination is handled by the anchor cursor
/// so we resume strictly after the last returned `(ts, id)` pair.
async fn traverse_directories_for_paths_created(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    let mut items: Vec<ThreadItem> = Vec::with_capacity(page_size);
    let mut scanned_files = 0usize;
    let mut more_matches_available = false;
    let mut visitor = FilesByCreatedAtVisitor {
        items: &mut items,
        page_size,
        anchor_state: AnchorState::new(anchor),
        more_matches_available,
        allowed_sources,
        provider_matcher,
        cwd_filters,
    };
    walk_rollout_files(&root, &mut scanned_files, &mut visitor).await?;
    more_matches_available = visitor.more_matches_available;

    let reached_scan_cap = scanned_files >= MAX_SCAN_FILES;
    if reached_scan_cap && !items.is_empty() {
        more_matches_available = true;
    }

    let next = if more_matches_available {
        build_next_cursor(&items, ThreadSortKey::CreatedAt)
    } else {
        None
    };
    Ok(ThreadsPage {
        items,
        next_cursor: next,
        num_scanned_files: scanned_files,
        reached_scan_cap,
    })
}

/// Walk the rollout directory tree to collect files by updated_at, then sort by
/// file mtime (updated_at) and apply pagination/filtering in that order.
///
/// Because updated_at is not encoded in filenames, this path must scan all
/// files up to the scan cap, then sort and filter by the anchor cursor.
///
/// NOTE: This can be optimized in the future if we store additional state on disk
/// to cache updated_at timestamps.
async fn traverse_directories_for_paths_updated(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    let mut items: Vec<ThreadItem> = Vec::with_capacity(page_size);
    let mut scanned_files = 0usize;
    let mut anchor_state = AnchorState::new(anchor);
    let mut more_matches_available = false;

    let mut candidates = collect_files_by_updated_at(&root, &mut scanned_files).await?;
    candidates.sort_by_key(|candidate| {
        let ts = candidate.updated_at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        (Reverse(ts), Reverse(candidate.id))
    });

    for candidate in candidates.into_iter() {
        let ts = candidate.updated_at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        if anchor_state.should_skip(ts, candidate.id) {
            continue;
        }
        if items.len() == page_size {
            more_matches_available = true;
            break;
        }

        let updated_at_fallback = candidate.updated_at.and_then(format_rfc3339);
        if let Some(item) = build_thread_item(
            candidate.path,
            allowed_sources,
            provider_matcher,
            cwd_filters,
            updated_at_fallback,
        )
        .await
        {
            items.push(item);
        }
    }

    let reached_scan_cap = scanned_files >= MAX_SCAN_FILES;
    if reached_scan_cap && !items.is_empty() {
        more_matches_available = true;
    }

    let next = if more_matches_available {
        build_next_cursor(&items, ThreadSortKey::UpdatedAt)
    } else {
        None
    };
    Ok(ThreadsPage {
        items,
        next_cursor: next,
        num_scanned_files: scanned_files,
        reached_scan_cap,
    })
}

async fn traverse_flat_paths_created(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    let mut items: Vec<ThreadItem> = Vec::with_capacity(page_size);
    let mut scanned_files = 0usize;
    let mut anchor_state = AnchorState::new(anchor);
    let mut more_matches_available = false;

    let files = collect_flat_rollout_files(&root, &mut scanned_files).await?;
    for (ts, id, path) in files.into_iter() {
        if anchor_state.should_skip(ts, id) {
            continue;
        }
        if items.len() == page_size {
            more_matches_available = true;
            break;
        }
        let updated_at = file_modified_time(&path)
            .await
            .unwrap_or(None)
            .and_then(format_rfc3339);
        if let Some(item) = build_thread_item(
            path,
            allowed_sources,
            provider_matcher,
            cwd_filters,
            updated_at,
        )
        .await
        {
            items.push(item);
        }
    }

    let reached_scan_cap = scanned_files >= MAX_SCAN_FILES;
    if reached_scan_cap && !items.is_empty() {
        more_matches_available = true;
    }

    let next = if more_matches_available {
        build_next_cursor(&items, ThreadSortKey::CreatedAt)
    } else {
        None
    };
    Ok(ThreadsPage {
        items,
        next_cursor: next,
        num_scanned_files: scanned_files,
        reached_scan_cap,
    })
}

async fn traverse_flat_paths_updated(
    root: PathBuf,
    page_size: usize,
    anchor: Option<Cursor>,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
) -> io::Result<ThreadsPage> {
    let mut items: Vec<ThreadItem> = Vec::with_capacity(page_size);
    let mut scanned_files = 0usize;
    let mut anchor_state = AnchorState::new(anchor);
    let mut more_matches_available = false;

    let mut candidates = collect_flat_files_by_updated_at(&root, &mut scanned_files).await?;
    candidates.sort_by_key(|candidate| {
        let ts = candidate.updated_at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        (Reverse(ts), Reverse(candidate.id))
    });

    for candidate in candidates.into_iter() {
        let ts = candidate.updated_at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        if anchor_state.should_skip(ts, candidate.id) {
            continue;
        }
        if items.len() == page_size {
            more_matches_available = true;
            break;
        }

        let updated_at_fallback = candidate.updated_at.and_then(format_rfc3339);
        if let Some(item) = build_thread_item(
            candidate.path,
            allowed_sources,
            provider_matcher,
            cwd_filters,
            updated_at_fallback,
        )
        .await
        {
            items.push(item);
        }
    }

    let reached_scan_cap = scanned_files >= MAX_SCAN_FILES;
    if reached_scan_cap && !items.is_empty() {
        more_matches_available = true;
    }

    let next = if more_matches_available {
        build_next_cursor(&items, ThreadSortKey::UpdatedAt)
    } else {
        None
    };
    Ok(ThreadsPage {
        items,
        next_cursor: next,
        num_scanned_files: scanned_files,
        reached_scan_cap,
    })
}

/// Pagination cursor token format: an RFC3339 timestamp with an optional `|thread_id` tie-breaker.
pub fn parse_cursor(token: &str) -> Option<Cursor> {
    let (timestamp_token, id) = match token.split_once('|') {
        Some((timestamp_token, id_token)) => {
            (timestamp_token, Some(Uuid::parse_str(id_token).ok()?))
        }
        None => (token, None),
    };

    let ts = OffsetDateTime::parse(timestamp_token, &Rfc3339)
        .ok()
        .or_else(|| {
            let format: &[FormatItem] =
                format_description!("[year]-[month]-[day]T[hour]-[minute]-[second]");
            PrimitiveDateTime::parse(timestamp_token, format)
                .ok()
                .map(PrimitiveDateTime::assume_utc)
        })?;

    Some(Cursor { ts, id })
}

fn build_next_cursor(items: &[ThreadItem], sort_key: ThreadSortKey) -> Option<Cursor> {
    let last = items.last()?;
    let (created_ts, id) = layout::parse_timestamp_uuid_from_rollout_path(&last.path)?;
    let ts = match sort_key {
        ThreadSortKey::CreatedAt => created_ts,
        ThreadSortKey::UpdatedAt => {
            let updated_at = last.updated_at.as_deref()?;
            OffsetDateTime::parse(updated_at, &Rfc3339).ok()?
        }
    };
    Some(Cursor::new_with_id(ts, id))
}

async fn build_thread_item(
    path: PathBuf,
    allowed_sources: &[SessionSource],
    provider_matcher: Option<&ProviderMatcher<'_>>,
    cwd_filters: Option<&[PathBuf]>,
    updated_at: Option<String>,
) -> Option<ThreadItem> {
    // Read head and detect preview-bearing events; goal previews can appear before
    // the first normal user message.
    let filter = HeadScanFilter {
        allowed_sources,
        provider_matcher,
        cwd_filters,
    };
    let summary = read_head_summary_for_listing(&path, filter).await?;
    thread_item_from_summary(path, summary, updated_at)
}

fn thread_item_from_summary(
    path: PathBuf,
    summary: HeadTailSummary,
    updated_at: Option<String>,
) -> Option<ThreadItem> {
    if !summary.saw_session_meta {
        return None;
    }
    let HeadTailSummary {
        thread_id,
        first_user_message,
        preview,
        cwd,
        git_branch,
        git_sha,
        git_origin_url,
        source,
        thread_source,
        root_thread_mode,
        agent_nickname,
        agent_role,
        agent_path,
        model_provider,
        cli_version,
        created_at,
        updated_at: mut summary_updated_at,
        ..
    } = summary;
    if summary_updated_at.is_none() {
        summary_updated_at = updated_at.or_else(|| created_at.clone());
    }
    Some(ThreadItem {
        path,
        thread_id,
        first_user_message,
        preview,
        title: None,
        cwd,
        git_branch,
        git_sha,
        git_origin_url,
        source,
        thread_source,
        root_thread_mode,
        agent_nickname,
        agent_role,
        agent_path,
        thread_status: None,
        model_provider,
        cli_version,
        created_at,
        updated_at: summary_updated_at,
    })
}

/// Read a single rollout file into the same summary item shape used by thread listing.
///
/// This is for callers that already resolved a rollout path and need the same
/// metadata/preview extraction as list operations without scanning the whole
/// sessions tree.
pub async fn read_thread_item_from_rollout(path: PathBuf) -> Option<ThreadItem> {
    build_thread_item(
        path,
        &[],
        /*provider_matcher*/ None,
        /*cwd_filters*/ None,
        /*updated_at*/ None,
    )
    .await
}

/// Collects immediate subdirectories of `parent`, parses their (string) names with `parse`,
/// and returns them sorted descending by the parsed key.
async fn collect_dirs_desc<T, F>(parent: &Path, parse: F) -> io::Result<Vec<(T, PathBuf)>>
where
    T: Ord + Copy,
    F: Fn(&str) -> Option<T>,
{
    let mut dir = tokio::fs::read_dir(parent).await?;
    let mut vec: Vec<(T, PathBuf)> = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        if entry
            .file_type()
            .await
            .map(|ft| ft.is_dir())
            .unwrap_or(false)
            && let Some(s) = entry.file_name().to_str()
            && let Some(v) = parse(s)
        {
            vec.push((v, entry.path()));
        }
    }
    vec.sort_by_key(|(v, _)| Reverse(*v));
    Ok(vec)
}

/// Collects files in a directory and parses them with `parse`.
async fn collect_files<T, F>(parent: &Path, parse: F) -> io::Result<Vec<T>>
where
    F: Fn(&str, &Path) -> Option<T>,
{
    let mut dir = tokio::fs::read_dir(parent).await?;
    let mut collected: Vec<T> = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        if entry
            .file_type()
            .await
            .map(|ft| ft.is_file())
            .unwrap_or(false)
            && let Some(s) = entry.file_name().to_str()
            && let Some(v) = parse(s, &entry.path())
        {
            collected.push(v);
        }
    }
    Ok(collected)
}

async fn collect_flat_rollout_files(
    root: &Path,
    scanned_files: &mut usize,
) -> io::Result<Vec<(OffsetDateTime, Uuid, PathBuf)>> {
    let mut dir = tokio::fs::read_dir(root).await?;
    let mut collected = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        if *scanned_files >= MAX_SCAN_FILES {
            break;
        }
        let file_type = entry.file_type().await?;
        if !file_type.is_file() && !file_type.is_dir() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name_str) = file_name.to_str() else {
            continue;
        };
        if !name_str.starts_with("rollout-") {
            continue;
        }
        if file_type.is_file() && (!name_str.ends_with(".jsonl") || name_str.contains(".compact-"))
        {
            continue;
        }
        let Some((ts, id)) = parse_timestamp_uuid_from_filename(name_str) else {
            continue;
        };
        *scanned_files += 1;
        if *scanned_files > MAX_SCAN_FILES {
            break;
        }
        let entry_path = entry.path();
        let path = if file_type.is_dir() {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or_else(|| layout::directory_base_segment_path(entry_path.as_path()))
        } else {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or(entry_path)
        };
        collected.push((ts, id, path));
    }
    collected.sort_by_key(|(ts, sid, _path)| (Reverse(*ts), Reverse(*sid)));
    Ok(collected)
}

async fn collect_rollout_day_files(
    day_path: &Path,
) -> io::Result<Vec<(OffsetDateTime, Uuid, PathBuf)>> {
    let mut dir = tokio::fs::read_dir(day_path).await?;
    let mut day_files = Vec::new();
    while let Some(entry) = dir.next_entry().await? {
        let file_type = entry.file_type().await?;
        if !file_type.is_file() && !file_type.is_dir() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name_str) = file_name.to_str() else {
            continue;
        };
        if !name_str.starts_with("rollout-") {
            continue;
        }
        if file_type.is_file() && (!name_str.ends_with(".jsonl") || name_str.contains(".compact-"))
        {
            continue;
        }
        let Some((ts, id)) = parse_timestamp_uuid_from_filename(name_str) else {
            continue;
        };
        let entry_path = entry.path();
        let path = if file_type.is_dir() {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or_else(|| layout::directory_base_segment_path(entry_path.as_path()))
        } else {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or(entry_path)
        };
        day_files.push((ts, id, path));
    }
    // Stable ordering within the same second: (timestamp desc, uuid desc)
    day_files.sort_by_key(|(ts, sid, _path)| (Reverse(*ts), Reverse(*sid)));
    Ok(day_files)
}

pub(crate) fn parse_timestamp_uuid_from_filename(name: &str) -> Option<(OffsetDateTime, Uuid)> {
    layout::parse_timestamp_uuid_from_session_name(name)
}

struct ThreadCandidate {
    path: PathBuf,
    id: Uuid,
    updated_at: Option<OffsetDateTime>,
}

async fn collect_files_by_updated_at(
    root: &Path,
    scanned_files: &mut usize,
) -> io::Result<Vec<ThreadCandidate>> {
    let mut candidates = Vec::new();
    let mut visitor = FilesByUpdatedAtVisitor {
        candidates: &mut candidates,
    };
    walk_rollout_files(root, scanned_files, &mut visitor).await?;

    Ok(candidates)
}

/// A rollout container's identity, without any head-summary extraction.
///
/// `path` is the container's current head segment (what a listing would report),
/// `filename_id` is the uuid parsed from the rollout file/directory name, and
/// `updated_at` is the head segment's mtime. These are exactly the fields
/// [`get_threads`] sorts by, so a caller can reproduce its ordering without
/// reading any file contents.
pub struct RolloutCandidate {
    /// Current head segment path for this container.
    pub path: PathBuf,
    /// Uuid parsed from the rollout name, used as the listing tie-breaker.
    pub filename_id: Uuid,
    /// Head segment modification time.
    pub updated_at: Option<OffsetDateTime>,
}

/// Lists rollout candidates under `root` (the sessions directory) without
/// reading file contents.
///
/// This performs the same traversal and filename parsing as [`get_threads`] but
/// skips the per-file head read. Callers that only need identity and ordering
/// can pair it with [`read_head_thread_id`] to avoid scanning head summaries.
///
/// Candidates come back in the listing's `UpdatedAt`-descending order: mtime
/// descending, then filename uuid descending. That is the order
/// [`get_threads`] uses before it starts dropping or paginating, so a caller
/// that keeps every candidate preserves the listing's order exactly.
///
/// A missing `root` yields an empty list rather than an error, matching
/// [`get_threads_in_root`]: a fresh install with no sessions yet must enumerate
/// as "no threads", not as a failure.
pub async fn list_rollout_candidates(root: &Path) -> io::Result<Vec<RolloutCandidate>> {
    if !root.exists() {
        return Ok(Vec::new());
    }
    let mut scanned_files = 0usize;
    let mut candidates = collect_files_by_updated_at(root, &mut scanned_files).await?;
    candidates.sort_by_key(|candidate| {
        let updated_at = candidate.updated_at.unwrap_or(OffsetDateTime::UNIX_EPOCH);
        (Reverse(updated_at), Reverse(candidate.id))
    });
    Ok(candidates
        .into_iter()
        .map(|candidate| RolloutCandidate {
            path: candidate.path,
            filename_id: candidate.id,
            updated_at: candidate.updated_at,
        })
        .collect())
}

/// Reads only the thread id of a rollout's first `session_meta`.
///
/// Returns `None` when no `session_meta` appears in the window
/// [`HeadSummaryAccumulator::wants_more`] allows *before* it has seen one,
/// which is `HEAD_RECORD_LIMIT` non-empty lines. That is exactly the condition
/// under which the listing drops a rollout entirely, so `None` here means "not
/// a listable thread".
///
/// This is the identity-only counterpart of [`read_head_summary`]: it stops at
/// the first `session_meta` instead of continuing up to
/// `HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT` lines to collect preview fields,
/// which is the bulk of a head read.
pub async fn read_head_thread_id(path: &Path) -> io::Result<Option<ThreadId>> {
    use tokio::io::AsyncBufReadExt;

    let path = if path.is_dir() {
        crate::recorder::resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path).await?;
    let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
    let mut line = String::new();
    let mut lines_scanned = 0usize;

    while lines_scanned < HEAD_RECORD_LIMIT {
        line.clear();
        if reader.read_line(&mut line).await? == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        lines_scanned += 1;
        // Necessary condition for the envelope type to be `session_meta`: the
        // literal name, or a `\uXXXX` escape that can spell one of its ASCII
        // characters. Same sound pre-filter used by the other rollout folds.
        if !trimmed.contains("session_meta") && !trimmed.contains("\\u") {
            continue;
        }
        let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) else {
            continue;
        };
        if let RolloutItem::SessionMeta(session_meta_line) = rollout_line.item {
            return Ok(Some(session_meta_line.meta.id));
        }
    }

    Ok(None)
}

async fn collect_flat_files_by_updated_at(
    root: &Path,
    scanned_files: &mut usize,
) -> io::Result<Vec<ThreadCandidate>> {
    let mut candidates = Vec::new();
    let mut dir = tokio::fs::read_dir(root).await?;
    while let Some(entry) = dir.next_entry().await? {
        if *scanned_files >= MAX_SCAN_FILES {
            break;
        }
        let file_type = entry.file_type().await?;
        if !file_type.is_file() && !file_type.is_dir() {
            continue;
        }
        let file_name = entry.file_name();
        let Some(name_str) = file_name.to_str() else {
            continue;
        };
        if !name_str.starts_with("rollout-") {
            continue;
        }
        if file_type.is_file() && (!name_str.ends_with(".jsonl") || name_str.contains(".compact-"))
        {
            continue;
        }
        let Some((_ts, id)) = parse_timestamp_uuid_from_filename(name_str) else {
            continue;
        };
        *scanned_files += 1;
        if *scanned_files > MAX_SCAN_FILES {
            break;
        }
        let entry_path = entry.path();
        let path = if file_type.is_dir() {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or_else(|| layout::directory_base_segment_path(entry_path.as_path()))
        } else {
            current_head_path_for_listing(entry_path.as_path())
                .await
                .unwrap_or(entry_path)
        };
        let updated_at = file_modified_time(&path).await.unwrap_or(None);
        candidates.push(ThreadCandidate {
            path,
            id,
            updated_at,
        });
    }

    Ok(candidates)
}

async fn current_head_path_for_listing(path: &Path) -> Option<PathBuf> {
    crate::recorder::resolve_current_segment_path(path)
        .await
        .ok()
        .filter(|head_path| head_path != path)
}

async fn walk_rollout_files(
    root: &Path,
    scanned_files: &mut usize,
    visitor: &mut impl RolloutFileVisitor,
) -> io::Result<()> {
    let year_dirs = collect_dirs_desc(root, |s| s.parse::<u16>().ok()).await?;

    'outer: for (_year, year_path) in year_dirs.iter() {
        if *scanned_files >= MAX_SCAN_FILES {
            break;
        }
        let month_dirs = collect_dirs_desc(year_path, |s| s.parse::<u8>().ok()).await?;
        for (_month, month_path) in month_dirs.iter() {
            if *scanned_files >= MAX_SCAN_FILES {
                break 'outer;
            }
            let day_dirs = collect_dirs_desc(month_path, |s| s.parse::<u8>().ok()).await?;
            for (_day, day_path) in day_dirs.iter() {
                if *scanned_files >= MAX_SCAN_FILES {
                    break 'outer;
                }
                let day_files = collect_rollout_day_files(day_path).await?;
                for (ts, id, path) in day_files.into_iter() {
                    *scanned_files += 1;
                    if *scanned_files > MAX_SCAN_FILES {
                        break 'outer;
                    }
                    if let ControlFlow::Break(()) =
                        visitor.visit(ts, id, path, *scanned_files).await
                    {
                        break 'outer;
                    }
                }
            }
        }
    }

    Ok(())
}

struct ProviderMatcher<'a> {
    filters: &'a [String],
    matches_default_provider: bool,
}

impl<'a> ProviderMatcher<'a> {
    fn new(filters: &'a [String], default_provider: &'a str) -> Option<Self> {
        if filters.is_empty() {
            return None;
        }

        let matches_default_provider = filters.iter().any(|provider| provider == default_provider);
        Some(Self {
            filters,
            matches_default_provider,
        })
    }

    fn matches(&self, session_provider: Option<&str>) -> bool {
        match session_provider {
            Some(provider) => self.filters.iter().any(|candidate| candidate == provider),
            None => self.matches_default_provider,
        }
    }
}

pub(crate) async fn read_head_summary(path: &Path) -> io::Result<HeadTailSummary> {
    Ok(read_head_summary_accumulator(path).await?.into_summary())
}

/// Filters that `build_thread_item` applies after reading the head summary.
///
/// Every input these filters inspect (`source`, `model_provider`, `cwd`) is set
/// by the `session_meta` line, so once that line is decoded we can decide
/// whether the file will be discarded and stop scanning its head immediately.
/// For a rejected file the extra lines only feed previews/timestamps that are
/// thrown away, so stopping early cannot change any observable output.
#[derive(Clone, Copy)]
struct HeadScanFilter<'a, 'b> {
    allowed_sources: &'a [SessionSource],
    provider_matcher: Option<&'a ProviderMatcher<'b>>,
    cwd_filters: Option<&'a [PathBuf]>,
}

impl<'a, 'b> HeadScanFilter<'a, 'b> {
    fn rejects(&self, summary: &HeadTailSummary) -> bool {
        if !self.allowed_sources.is_empty()
            && !summary
                .source
                .as_ref()
                .is_some_and(|source| self.allowed_sources.contains(source))
        {
            return true;
        }
        if let Some(matcher) = self.provider_matcher
            && !matcher.matches(summary.model_provider.as_deref())
        {
            return true;
        }
        if let Some(cwd_filters) = self.cwd_filters
            && !summary.cwd.as_ref().is_some_and(|cwd| {
                cwd_filters
                    .iter()
                    .any(|filter| path_utils::paths_match_after_normalization(cwd, filter))
            })
        {
            return true;
        }
        false
    }
}

// Counts head-summary lines skipped without decoding because
// `resume_head_line_is_inert` proved they cannot change any summary field.
//
// The skip is invisible in the output (it yields the same summary), so a test
// that only compares summaries cannot tell whether the fast path ran. This
// counter is what makes a silently disabled fast path fail loudly.
#[cfg(test)]
thread_local! {
    static HEAD_SUMMARY_SKIPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_head_summary_skips() -> usize {
    HEAD_SUMMARY_SKIPS.with(|skips| skips.replace(0))
}

// Test-only kill switch, so a test can force every line through the typed
// parser and assert the summary is unchanged.
#[cfg(test)]
thread_local! {
    static HEAD_SUMMARY_SKIP_DISABLED: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn set_head_summary_skip_disabled(disabled: bool) {
    HEAD_SUMMARY_SKIP_DISABLED.with(|flag| flag.set(disabled));
}

#[cfg(test)]
fn head_summary_skip_disabled() -> bool {
    HEAD_SUMMARY_SKIP_DISABLED.with(std::cell::Cell::get)
}

#[cfg(not(test))]
fn head_summary_skip_disabled() -> bool {
    false
}

// Counts `canonical_head_envelope` calls so a test can prove the head scan
// computes the envelope once per line rather than once per predicate.
#[cfg(test)]
thread_local! {
    static CANONICAL_HEAD_ENVELOPE_CALLS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_canonical_head_envelope_calls() -> usize {
    CANONICAL_HEAD_ENVELOPE_CALLS.with(|calls| calls.replace(0))
}

// Test-only switch that forces the pre-optimization path: recompute the
// envelope separately inside each predicate, i.e. two scans per line.
#[cfg(test)]
thread_local! {
    static HEAD_SUMMARY_DOUBLE_ENVELOPE_SCAN: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(crate) fn set_head_summary_double_envelope_scan(enabled: bool) {
    HEAD_SUMMARY_DOUBLE_ENVELOPE_SCAN.with(|flag| flag.set(enabled));
}

#[cfg(test)]
fn head_summary_double_envelope_scan() -> bool {
    HEAD_SUMMARY_DOUBLE_ENVELOPE_SCAN.with(std::cell::Cell::get)
}

#[cfg(not(test))]
fn head_summary_double_envelope_scan() -> bool {
    false
}

pub(crate) async fn read_head_summary_accumulator(
    path: &Path,
) -> io::Result<HeadSummaryAccumulator> {
    read_head_summary_accumulator_filtered(path, None).await
}

/// Whether the head window *may* contain a preview-bearing event.
///
/// This is a cheap superset test over exactly the same window that
/// [`read_head_summary_accumulator_filtered`] scans (`HEAD_RECORD_LIMIT`
/// non-empty lines, `HEAD_BYTE_LIMIT` post-`session_meta` bytes, same
/// `BufReader`/`read_until` framing). It answers one question: could the full
/// scan below produce a non-empty `preview` / `first_user_message`?
///
/// The only ways [`event_msg_preview`] yields a preview are the `event_msg`
/// discriminators in [`EVENT_MSG_PREVIEW_DISCRIMINATORS`] (`user_message`,
/// `thread_goal_updated`). The recorder writes lines with
/// `serde_json::to_string`, which never escapes `_`, and the discriminator
/// values contain no characters a serializer would escape, so those literals
/// appear verbatim in any line that could carry a preview — regardless of
/// whitespace, field order, or `\u` escapes elsewhere in the line.
///
/// Consequence for callers: if this returns `false`, a full scan would yield
/// an empty preview and an empty first-user-message, so skipping it is exactly
/// equivalent. If it returns `true` (including false positives from the literal
/// appearing inside some other payload), the caller must run the full scan to
/// stay byte-for-byte equivalent. This function never changes what a scan
/// returns; it only lets a caller avoid a scan that is provably preview-free.
pub async fn head_window_may_contain_preview(path: &Path) -> io::Result<bool> {
    use tokio::io::AsyncBufReadExt;
    use tokio::io::AsyncReadExt;

    let path = if path.is_dir() {
        crate::recorder::resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path.as_path()).await?;
    let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
    let mut line_bytes: Vec<u8> = Vec::new();
    let mut nonempty_lines = 0usize;
    let mut post_meta_budget: u64 = HEAD_BYTE_LIMIT;
    let mut saw_session_meta = false;

    loop {
        // Mirror `HeadSummaryAccumulator::wants_more` at the top of the loop so
        // this probe stops on exactly the same line as the scan. Before the meta
        // line the scan allows `HEAD_RECORD_LIMIT` lines; after it, up to
        // `HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT` lines or the byte cap.
        // The scan's additional "stop once preview AND first-user-message are
        // both set" early exit is intentionally NOT mirrored: continuing reads
        // *more* lines, which keeps this probe a superset of the scan.
        if saw_session_meta {
            if nonempty_lines >= HEAD_RECORD_LIMIT + USER_EVENT_SCAN_LIMIT
                || post_meta_budget == 0
            {
                break;
            }
        } else if nonempty_lines >= HEAD_RECORD_LIMIT {
            break;
        }

        line_bytes.clear();
        let read = if saw_session_meta {
            (&mut reader)
                .take(post_meta_budget)
                .read_until(b'\n', &mut line_bytes)
                .await?
        } else {
            reader.read_until(b'\n', &mut line_bytes).await?
        };
        if read == 0 {
            break;
        }
        if saw_session_meta {
            post_meta_budget = post_meta_budget.saturating_sub(read as u64);
        }
        let line = String::from_utf8_lossy(&line_bytes);
        let trimmed = line.trim();
        // Mirror the scanner's emptiness test exactly (`line.trim().is_empty()`),
        // including Unicode whitespace, so this probe never skips a line the scan
        // would have counted toward `HEAD_RECORD_LIMIT`.
        if trimmed.is_empty() {
            continue;
        }
        nonempty_lines += 1;
        // A preview can only come from a line carrying one of the preview
        // discriminators, so check that first (cheap, no decode). This runs on
        // every line, including any before `session_meta`, exactly as the scan
        // processes `event_msg` lines regardless of the meta line.
        if EVENT_MSG_PREVIEW_DISCRIMINATORS
            .iter()
            .any(|marker| memchr::memmem::find(&line_bytes, marker.as_bytes()).is_some())
        {
            return Ok(true);
        }
        // Detect `session_meta` the way the scanner does: only a line that
        // actually decodes to `RolloutItem::SessionMeta` starts the post-meta
        // byte budget. A string-prefix heuristic would start the budget on a
        // non-meta first line, truncate a large following line at the cap, and
        // under-read lines the scanner would still visit — the dangerous
        // "silently drop a preview" direction. Decoding here is bounded: it runs
        // only until the meta line is found (the first line on real rollouts).
        // Necessary-condition prefilter before decoding (same sound prefilter
        // `read_head_thread_id` uses): the `type` tag must appear literally, or
        // be spelled with `\u` escapes. Failing to recognize a real
        // `session_meta` here would keep this probe in the pre-meta window and
        // under-read, so the prefilter errs toward decoding.
        if !saw_session_meta
            && (memchr::memmem::find(&line_bytes, b"session_meta").is_some()
                || memchr::memmem::find(&line_bytes, b"\\u").is_some())
            && let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed)
            && matches!(rollout_line.item, RolloutItem::SessionMeta(_))
        {
            saw_session_meta = true;
        }
    }
    Ok(false)
}

/// Upper bound on the bytes read from a rollout head *after* `session_meta`.
///
/// The `session_meta` line itself is read unbounded (it is normally the first
/// line and tiny, but a thread must never be dropped because its meta line is
/// large or late), so this cap only bounds the preview/timestamp scan that
/// follows. On the live corpus the deepest preview line observed is ~5.2 MB;
/// the cap leaves headroom above that while bounding worst-case per-file I/O.
/// This is an empirical (corpus-based) bound, not a structural guarantee: if a
/// rollout packs >6 MB of post-meta content before its first preview, that
/// thread may list without a preview. It never drops the thread itself.
const HEAD_BYTE_LIMIT: u64 = 6 * 1024 * 1024;

// Counts bytes actually read from rollout heads, so tests can prove that the
// filter push-down stops early and that the byte cap is enforced.
#[cfg(test)]
thread_local! {
    static HEAD_BYTES_READ: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_head_bytes_read() -> u64 {
    HEAD_BYTES_READ.with(|bytes| bytes.replace(0))
}

#[cfg(not(test))]
fn record_head_bytes(_read: usize) {}

#[cfg(test)]
fn record_head_bytes(read: usize) {
    HEAD_BYTES_READ.with(|bytes| bytes.set(bytes.get() + read as u64));
}

// Counts memo hits so tests can prove the cache is consulted and invalidated.
#[cfg(test)]
thread_local! {
    static HEAD_CACHE_HITS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_head_cache_hits() -> usize {
    HEAD_CACHE_HITS.with(|hits| hits.replace(0))
}

// Counts rollout records decoded by `read_head_for_summary`. Lets a test prove
// that `read_session_meta_line` stops at the leading record instead of decoding
// the rest of the head window.
//
// Like `HEAD_BYTES_READ` this is thread-local, so the assertions that read it
// rely on the `#[tokio::test]` current-thread runtime keeping the read and the
// take on one thread.
#[cfg(test)]
thread_local! {
    static HEAD_RECORDS_DECODED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[cfg(test)]
pub(crate) fn take_head_records_decoded() -> usize {
    HEAD_RECORDS_DECODED.with(|records| records.replace(0))
}

#[cfg(not(test))]
fn record_head_record_decoded() {}

#[cfg(test)]
fn record_head_record_decoded() {
    HEAD_RECORDS_DECODED.with(|records| records.set(records.get() + 1));
}

#[cfg(test)]
pub(crate) fn clear_head_summary_cache() {
    if let Ok(mut cache) = head_summary_cache().lock() {
        cache.entries.clear();
    }
}

/// Test-only entry point that runs the listing head read with a source filter.
#[cfg(test)]
pub(crate) async fn read_head_summary_for_listing_with_sources(
    path: &Path,
    allowed_sources: &[SessionSource],
) -> Option<HeadTailSummary> {
    let filter = HeadScanFilter {
        allowed_sources,
        provider_matcher: None,
        cwd_filters: None,
    };
    read_head_summary_for_listing(path, filter).await
}

/// Process-local memo for decoded head summaries.
///
/// Thread listing repeatedly re-reads the same rollout heads (each page request
/// and each filter variant rescans every file). A rollout is append-only, so a
/// head summary stays valid as long as `(len, mtime)` is unchanged; when either
/// moves the entry is re-read. Invalidation relies on the append-only contract:
/// every production write (`apply_thread_memory_mode` etc.) appends, which
/// always changes `len`. An in-place rewrite that keeps the exact same length is
/// *not* detected, so any future in-place rewrite path must invalidate this
/// cache explicitly. The cache holds only the parsed head facts (never message
/// bodies) and is bounded so a long-lived server cannot grow it without limit.
fn head_summary_cache() -> &'static Mutex<HeadSummaryCache> {
    static CACHE: OnceLock<Mutex<HeadSummaryCache>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HeadSummaryCache::default()))
}

#[derive(Default)]
struct HeadSummaryCache {
    entries: HashMap<PathBuf, HeadCacheEntry>,
    // Bumped on every insert so the lowest `stamp` is evicted once full.
    next_stamp: u64,
}

struct HeadCacheEntry {
    len: u64,
    modified: Option<std::time::SystemTime>,
    summary: HeadTailSummary,
    stamp: u64,
}

/// Upper bound on memoized heads.
///
/// A single listing page touches at most `MAX_SCAN_FILES` files, but a typical
/// corpus is a few hundred rollouts; capping at 4096 comfortably holds the whole
/// corpus of an active machine while bounding memory (each entry is a small
/// summary, not a file body).
const HEAD_CACHE_CAPACITY: usize = 4096;

impl HeadSummaryCache {
    fn get(
        &self,
        path: &Path,
        len: u64,
        modified: Option<std::time::SystemTime>,
    ) -> Option<&HeadTailSummary> {
        let entry = self.entries.get(path)?;
        (entry.len == len && entry.modified == modified).then_some(&entry.summary)
    }

    fn insert(
        &mut self,
        path: PathBuf,
        len: u64,
        modified: Option<std::time::SystemTime>,
        summary: HeadTailSummary,
    ) {
        if self.entries.len() >= HEAD_CACHE_CAPACITY && !self.entries.contains_key(&path) {
            if let Some(oldest) = self
                .entries
                .iter()
                .min_by_key(|(_, entry)| entry.stamp)
                .map(|(path, _)| path.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        let stamp = self.next_stamp;
        // `wrapping_add` is safe here: reaching a wrap needs 2^64 inserts, far
        // beyond any process lifetime, so the "evict lowest stamp" ordering
        // never misbehaves in practice.
        self.next_stamp = self.next_stamp.wrapping_add(1);
        self.entries.insert(
            path,
            HeadCacheEntry {
                len,
                modified,
                summary,
                stamp,
            },
        );
    }
}

/// Read a head summary for listing, applying the scan filters and the memo.
///
/// Returns `None` when the file is rejected by a filter (the same outcome the
/// caller produced by filtering a full summary after the fact).
async fn read_head_summary_for_listing(
    path: &Path,
    filter: HeadScanFilter<'_, '_>,
) -> Option<HeadTailSummary> {
    let meta = tokio::fs::metadata(path).await.ok()?;
    let len = meta.len();
    let modified = meta.modified().ok();

    if let Ok(cache) = head_summary_cache().lock()
        && let Some(summary) = cache.get(path, len, modified)
    {
        #[cfg(test)]
        HEAD_CACHE_HITS.with(|hits| hits.set(hits.get() + 1));
        return (!filter.rejects(summary)).then(|| (*summary).clone());
    }

    let accumulator = read_head_summary_accumulator_filtered(path, Some(filter))
        .await
        .ok()?;
    if accumulator.filtered_out() {
        return None;
    }
    let summary = accumulator.into_summary();
    if !summary.saw_session_meta {
        return None;
    }
    if let Ok(mut cache) = head_summary_cache().lock() {
        cache.insert(path.to_path_buf(), len, modified, summary.clone());
    }
    Some(summary)
}

async fn read_head_summary_accumulator_filtered(
    path: &Path,
    filter: Option<HeadScanFilter<'_, '_>>,
) -> io::Result<HeadSummaryAccumulator> {
    use tokio::io::AsyncBufReadExt;
    use tokio::io::AsyncReadExt;

    let file = tokio::fs::File::open(path).await?;
    let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
    let mut accumulator = HeadSummaryAccumulator::default();
    // Read bytes rather than `read_line`: a `take`-truncated line can end in the
    // middle of a multi-byte UTF-8 character, and `read_line` would surface that
    // as `InvalidData` and abort the whole scan (dropping the thread). Lossy
    // conversion turns such a truncation into replacement characters, so the
    // half-line simply fails JSON parsing and is ignored, as intended. As a
    // side effect, a file with genuinely invalid UTF-8 bytes is skipped line by
    // line rather than erroring out the whole scan (real rollouts are always
    // valid UTF-8, so this is only a leniency, not a behavior change in practice).
    let mut line_bytes: Vec<u8> = Vec::new();
    // The byte budget applies only *after* `session_meta` is decoded. Lines
    // before it (normally just the meta line) are read unbounded, exactly like
    // the pre-optimization reader, so a large or late `session_meta` is never
    // truncated away. Bounding post-meta reads is what caps the expensive
    // preview scan without changing whether a thread is listable.
    let mut post_meta_budget: u64 = HEAD_BYTE_LIMIT;

    while accumulator.wants_more() {
        line_bytes.clear();
        // Once the meta line is decoded, cap each subsequent read by the
        // remaining budget. `take` truncates a pathological line at the limit;
        // the resulting half-line parses as invalid JSON and is ignored (via the
        // lossy conversion above), which is the intended "never read past the
        // cap" behavior.
        let read = if accumulator.summary().saw_session_meta {
            (&mut reader)
                .take(post_meta_budget)
                .read_until(b'\n', &mut line_bytes)
                .await?
        } else {
            reader.read_until(b'\n', &mut line_bytes).await?
        };
        if read == 0 {
            break;
        }
        record_head_bytes(read);
        if accumulator.summary().saw_session_meta {
            post_meta_budget = post_meta_budget.saturating_sub(read as u64);
        }
        let line = String::from_utf8_lossy(&line_bytes);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // The envelope scan is the expensive part of both predicates (it walks
        // the whole payload on large lines). Compute it once per line instead
        // of once per predicate; the predicates themselves are pure. The test
        // switch recomputes it inside each predicate to exercise the old path.
        let double_scan = head_summary_double_envelope_scan();
        let envelope = if double_scan {
            None
        } else {
            canonical_head_envelope(trimmed)
        };
        let class = if double_scan {
            classify_head_line(trimmed, !accumulator.needs_response_item_timestamp())
        } else {
            classify_head_envelope(envelope, !accumulator.needs_response_item_timestamp())
        };
        match class {
            HeadLineClass::Ignorable => accumulator.observe_opaque_line(),
            HeadLineClass::Full => {
                // A full-class line that `resume_head_line_is_inert` proves
                // cannot contribute any summary field is counted without
                // decoding. That covers the bulk of `event_msg` lines
                // (`item_completed`, `token_count`, `exec_command_end`, ...),
                // which `classify_head_line` cannot rule out because only the
                // payload reveals the discriminator.
                let inert = if double_scan {
                    resume_head_line_is_inert(trimmed)
                } else {
                    resume_head_envelope_is_inert(envelope, trimmed)
                };
                if !head_summary_skip_disabled() && inert {
                    #[cfg(test)]
                    HEAD_SUMMARY_SKIPS.with(|skips| skips.set(skips.get() + 1));
                    accumulator.observe_opaque_line();
                    continue;
                }
                let rollout_line = serde_json::from_str::<RolloutLine>(trimmed).ok();
                accumulator.observe_nonempty_line(rollout_line.as_ref());
                // Once `session_meta` is decoded, a filter that rejects this file
                // can stop the scan: everything after it only feeds fields that
                // the caller discards.
                if let Some(filter) = filter
                    && accumulator.summary().saw_session_meta
                    && filter.rejects(accumulator.summary())
                {
                    accumulator.filtered_out = true;
                    break;
                }
            }
        }
    }

    Ok(accumulator)
}

/// The pre-optimization reader, kept as the equivalence reference for tests.
#[cfg(test)]
async fn reference_head_summary_for_tests(path: &Path) -> io::Result<HeadTailSummary> {
    use tokio::io::AsyncBufReadExt;

    let file = tokio::fs::File::open(path).await?;
    let reader = tokio::io::BufReader::new(file);
    let mut lines = reader.lines();
    let mut accumulator = HeadSummaryAccumulator::default();

    while accumulator.wants_more() {
        let line_opt = lines.next_line().await?;
        let Some(line) = line_opt else { break };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let rollout_line = serde_json::from_str::<RolloutLine>(trimmed).ok();
        accumulator.observe_nonempty_line(rollout_line.as_ref());
    }

    Ok(accumulator.into_summary())
}

/// Asserts the optimized reader matches the pre-optimization reference on `path`.
///
/// Returns how many lines the optimized reader skipped without decoding, so tests can also check
/// that the fast path was actually taken.
#[cfg(test)]
pub(crate) async fn assert_head_summary_matches_reference(path: &Path) -> io::Result<usize> {
    let optimized = read_head_summary_accumulator(path).await?;
    let opaque_lines = optimized.opaque_lines();
    let optimized = optimized.into_summary();
    let reference = reference_head_summary_for_tests(path).await?;
    if optimized != reference {
        return Err(io::Error::other(format!(
            "optimized head summary diverged from reference\noptimized: {optimized:?}\nreference: {reference:?}"
        )));
    }
    Ok(opaque_lines)
}

enum HeadLineClass {
    /// A line that provably cannot change the head summary, so it is counted without decoding.
    Ignorable,
    /// Anything else: read and parse it exactly as before.
    Full,
}

/// Classifies a trimmed line from its canonical envelope.
///
/// The check is deliberately narrow: it only recognizes the canonical
/// `{"timestamp":"<ts>","type":"<type>","payload":{...}}` line whose payload is the last top-level
/// key. Anything else falls back to the typed parser, so duplicate keys, unusual whitespace,
/// escapes and legacy shapes keep their old semantics.
fn classify_head_line(trimmed: &str, created_at_set: bool) -> HeadLineClass {
    classify_head_envelope(canonical_head_envelope(trimmed), created_at_set)
}

/// [`classify_head_line`] with the envelope already computed.
fn classify_head_envelope(
    envelope: Option<(&[u8], &[u8])>,
    created_at_set: bool,
) -> HeadLineClass {
    let Some((item_type, _payload)) = envelope else {
        return HeadLineClass::Full;
    };

    let ignorable = item_type == b"turn_context"
        || item_type == b"compacted"
        // A response item only contributes the `created_at` fallback, and only while it is unset.
        || (item_type == b"response_item" && created_at_set);
    if ignorable {
        HeadLineClass::Ignorable
    } else {
        HeadLineClass::Full
    }
}

/// The `event_msg` discriminators [`event_msg_preview`] can turn into a
/// `preview` / `first_user_message` fact.
///
/// Kept in sync with [`event_msg_preview`] by construction: every preview arm
/// routes through [`preview_source`], which debug-asserts its discriminator is
/// listed here, and `preview_sources_are_never_skipped_by_the_head_fast_path`
/// asserts this list stays a subset of [`RESUME_HEAD_EVENT_DISCRIMINATORS`].
pub(crate) const EVENT_MSG_PREVIEW_DISCRIMINATORS: [&str; 2] =
    ["user_message", "thread_goal_updated"];

/// The `event_msg` discriminators the loaded-resume head can still observe: the
/// preview sources plus the retained run config (which the head does not need,
/// so listing it only makes the fast path skip less, never more).
pub(crate) const RESUME_HEAD_EVENT_DISCRIMINATORS: [&str; 3] = [
    "user_message",
    "thread_goal_updated",
    "thread_run_config_updated",
];

/// Whether a canonical rollout line can never change the loaded-resume
/// projection's head output.
///
/// The projection keeps only the first `session_meta`, the latest
/// `thread_run_config_updated`, and the summary facts contributed by
/// `user_message` / `thread_goal_updated` events. Every other known
/// `event_msg` — and every `turn_context` / `compacted` line — is inert for
/// [`HeadSummaryAccumulator`] apart from counting toward the scan window, which
/// [`HeadSummaryAccumulator::observe_opaque_line`] preserves exactly. Skipping
/// the decode matters because one `turn_context` or `item_completed` line can
/// carry hundreds of kilobytes that would be thrown away.
///
/// Deliberately narrow: anything that is not the canonical
/// `{"timestamp":..,"type":..,"payload":{..}}` envelope falls back to the typed
/// parser, so legacy shapes keep their old semantics. An unknown
/// `event_msg` discriminator also falls back, so genuine parse errors on
/// unfamiliar events are still counted. A head-observable discriminator
/// anywhere later in the line forces a fallback too, because the typed
/// parser's DOM fallback is last-key-wins.
///
/// Like the tail fast path, the envelope check proves structure, not JSON
/// validity, so a canonical-prefix inert line with a trailing comma is skipped
/// instead of counted in `parse_errors`. That is the same documented
/// difference [`classify_head_line`] already has, it affects no retained item,
/// and no caller of this projection branches on `parse_errors`.
///
/// This overlaps with `recorder::is_skippable_loaded_resume_item`, which serves
/// the tail scan. The two differ on purpose: the tail keeps nothing but the run
/// config, while the head also needs the summary preview, so a
/// `user_message`/`thread_goal_updated` line is skippable there and not here.
pub(crate) fn resume_head_line_is_inert(trimmed: &str) -> bool {
    resume_head_envelope_is_inert(canonical_head_envelope(trimmed), trimmed)
}

/// [`resume_head_line_is_inert`] with the envelope already computed.
///
/// `trimmed` is still needed for the conservative "a head-observable
/// discriminator appears anywhere in the line" guard, which scans the whole
/// line rather than only the payload.
fn resume_head_envelope_is_inert(envelope: Option<(&[u8], &[u8])>, trimmed: &str) -> bool {
    let Some((item_type, payload)) = envelope else {
        return false;
    };
    match item_type {
        b"turn_context" | b"compacted" => true,
        b"event_msg" => {
            let Some(rest) = payload.strip_prefix(b"\"type\":\"") else {
                return false;
            };
            let Some(end) = rest.iter().position(|byte| matches!(byte, b'"' | b'\\')) else {
                return false;
            };
            let Ok(discriminator) = std::str::from_utf8(&rest[..end]) else {
                return false;
            };
            if RESUME_HEAD_EVENT_DISCRIMINATORS.contains(&discriminator) {
                return false;
            }
            if !protocol::protocol::EventMsg::is_known_discriminator(discriminator) {
                return false;
            }
            !RESUME_HEAD_EVENT_DISCRIMINATORS
                .iter()
                .any(|known| memchr::memmem::find(trimmed.as_bytes(), known.as_bytes()).is_some())
        }
        _ => false,
    }
}

/// Splits a canonical rollout envelope into its `type` value and the payload body.
///
/// Returns `None` unless the line is exactly `{"timestamp":"<ts>","type":"<type>","payload":{...}}`
/// with the payload object closing the line, so callers only take the fast path when no top-level
/// key can follow the payload. The payload body is everything after the payload's opening brace.
///
/// Callers may treat a returned envelope as "the payload cannot change what they need". That is
/// sound because a payload the typed parser would have rejected (malformed escape, trailing comma)
/// is one the callers would have dropped anyway: `read_head_summary` discards parse errors, and
/// `read_head_for_summary` never keeps `turn_context`/`compacted` lines.
fn canonical_head_envelope(trimmed: &str) -> Option<(&[u8], &[u8])> {
    #[cfg(test)]
    CANONICAL_HEAD_ENVELOPE_CALLS.with(|calls| calls.set(calls.get() + 1));
    let text = trimmed.as_bytes();
    let Some(rest) = text.strip_prefix(b"{\"timestamp\":\"") else {
        return None;
    };
    let Some(timestamp_end) = rest.iter().take(65).position(|byte| matches!(byte, b'"' | b'\\'))
    else {
        return None;
    };
    if rest[timestamp_end] != b'"' {
        return None;
    }
    let Some(rest) = rest[timestamp_end + 1..].strip_prefix(b",\"type\":\"") else {
        return None;
    };
    let Some(type_end) = rest.iter().position(|byte| matches!(byte, b'"' | b'\\')) else {
        return None;
    };
    if rest[type_end] != b'"' {
        return None;
    }
    let item_type = &rest[..type_end];
    let Some(payload) = rest[type_end + 1..].strip_prefix(b",\"payload\":{") else {
        return None;
    };
    if !payload_closes_envelope_in_string_aware_scan(payload) {
        return None;
    }
    Some((item_type, payload))
}

/// Whether a canonical envelope's `payload` object closes the line exactly at the end.
///
/// Jumps between the only bytes that matter with SIMD search instead of walking
/// every payload byte: a head line can carry a multi-hundred-kilobyte
/// `turn_context` snapshot, and a scalar scan over it costs milliseconds.
/// Strings are skipped whole, so a `}` inside a payload string cannot close the
/// object early. This is not a JSON validator: it only proves that no top-level
/// key follows the payload. A trailing comma inside the payload still counts as
/// canonical here; that is fine because the typed parser would have rejected
/// the line and the callers drop rejected lines either way.
pub(crate) fn payload_closes_envelope_in_string_aware_scan(payload: &[u8]) -> bool {
    // `payload` starts right after the envelope's `"payload":{`, so its last
    // byte is the envelope's own closing `}` and the payload's closing `}`
    // sits at `len - 2`.
    if payload.len() < 2 || payload[payload.len() - 1] != b'}' {
        return false;
    }
    let mut depth = 1usize;
    let mut cursor = 0usize;
    while cursor < payload.len() {
        let Some(found) = memchr::memchr3(b'"', b'{', b'}', &payload[cursor..]) else {
            return false;
        };
        let index = cursor + found;
        match payload[index] {
            b'"' => {
                // Skip the whole string so braces inside it cannot move depth.
                let mut next = index + 1;
                loop {
                    let Some(quote) = memchr::memchr(b'"', &payload[next..]) else {
                        return false;
                    };
                    let quote_index = next + quote;
                    let mut backslashes = 0usize;
                    let mut probe = quote_index;
                    while probe > 0 && payload[probe - 1] == b'\\' {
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
                let Some(next) = depth.checked_sub(1) else {
                    return false;
                };
                depth = next;
                if depth == 0 {
                    return index + 2 == payload.len();
                }
                cursor = index + 1;
            }
        }
    }
    false
}

/// Read up to `HEAD_RECORD_LIMIT` records from the start of the rollout file at `path`.
/// This should be enough to produce a summary including the session meta line.
pub async fn read_head_for_summary(path: &Path) -> io::Result<Vec<serde_json::Value>> {
    use tokio::io::AsyncBufReadExt;

    let path = if path.is_dir() {
        crate::recorder::resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path).await?;
    let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
    let mut head = Vec::new();
    let mut line = String::new();

    while head.len() < HEAD_RECORD_LIMIT {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            break;
        }
        record_head_bytes(read);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        // This projection only keeps `session_meta` and `response_item`, so an envelope that
        // provably is neither can be skipped without decoding its payload.
        if is_skippable_head_envelope(trimmed) {
            continue;
        }
        if let Ok(envelope) =
            serde_json::from_str::<crate::recorder::RolloutEnvelope>(trimmed)
            && !matches!(envelope.item_type.as_str(), "session_meta" | "response_item")
        {
            continue;
        }
        record_head_record_decoded();
        if let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) {
            match rollout_line.item {
                RolloutItem::SessionMeta(session_meta_line) => {
                    if let Ok(value) = serde_json::to_value(session_meta_line) {
                        head.push(value);
                    }
                }
                RolloutItem::ResponseItem(item) => {
                    if let Ok(value) = serde_json::to_value(item) {
                        head.push(value);
                    }
                }
                RolloutItem::Compacted(_)
                | RolloutItem::TurnContext(_)
                | RolloutItem::EventMsg(_) => {}
            }
        }
    }

    Ok(head)
}

/// The pre-optimization `read_head_for_summary`, kept as the equivalence reference for tests.
#[cfg(test)]
pub(crate) async fn reference_head_for_summary_for_tests(
    path: &Path,
) -> io::Result<Vec<serde_json::Value>> {
    use tokio::io::AsyncBufReadExt;

    let file = tokio::fs::File::open(path).await?;
    let reader = tokio::io::BufReader::new(file);
    let mut lines = reader.lines();
    let mut head = Vec::new();

    while head.len() < HEAD_RECORD_LIMIT {
        let Some(line) = lines.next_line().await? else {
            break;
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(envelope) =
            serde_json::from_str::<crate::recorder::RolloutEnvelope>(trimmed)
            && !matches!(envelope.item_type.as_str(), "session_meta" | "response_item")
        {
            continue;
        }
        if let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) {
            match rollout_line.item {
                RolloutItem::SessionMeta(session_meta_line) => {
                    if let Ok(value) = serde_json::to_value(session_meta_line) {
                        head.push(value);
                    }
                }
                RolloutItem::ResponseItem(item) => {
                    if let Ok(value) = serde_json::to_value(item) {
                        head.push(value);
                    }
                }
                RolloutItem::Compacted(_)
                | RolloutItem::TurnContext(_)
                | RolloutItem::EventMsg(_) => {}
            }
        }
    }

    Ok(head)
}

/// Whether a canonical envelope is provably neither `session_meta` nor `response_item`.
///
/// `read_head_for_summary` only retains those two types, so skipping such a line is equivalent to
/// parsing it and dropping it. Non-canonical shapes fall back to the envelope check and the typed
/// parser, so duplicate keys and legacy layouts keep their old behavior.
fn is_skippable_head_envelope(trimmed: &str) -> bool {
    let Some((item_type, _payload)) = canonical_head_envelope(trimmed) else {
        return false;
    };
    item_type == b"turn_context" || item_type == b"compacted"
}

fn strip_user_message_prefix(text: &str) -> &str {
    match text.find(USER_MESSAGE_BEGIN) {
        Some(idx) => text[idx + USER_MESSAGE_BEGIN.len()..].trim(),
        None => text.trim(),
    }
}

/// Returns `preview` after asserting that `discriminator` is registered as a
/// preview source in [`EVENT_MSG_PREVIEW_DISCRIMINATORS`].
///
/// The head fast path skips every `event_msg` discriminator that is *not* in
/// that list (plus the retained run config), so a preview arm that produced a
/// value without registering would let its lines be dropped. Routing every arm
/// through this helper turns that omission into a failing assertion instead of
/// a silent preview loss.
fn preview_source(discriminator: &'static str, preview: Option<String>) -> Option<String> {
    if preview.is_some() {
        debug_assert!(
            EVENT_MSG_PREVIEW_DISCRIMINATORS.contains(&discriminator),
            "event_msg_preview produced a preview for {discriminator:?}, which is missing from \
             EVENT_MSG_PREVIEW_DISCRIMINATORS; add it so the head fast path never skips it"
        );
    }
    preview
}

fn event_msg_preview(event: &EventMsg) -> Option<String> {
    match event {
        EventMsg::UserMessage(user) => {
            let message = strip_user_message_prefix(user.message.as_str());
            let preview = if !message.is_empty() {
                Some(message.to_string())
            } else if user
                .images
                .as_ref()
                .is_some_and(|images| !images.is_empty())
                || !user.local_images.is_empty()
            {
                Some("[Image]".to_string())
            } else {
                None
            };
            preview_source("user_message", preview)
        }
        EventMsg::ThreadGoalUpdated(event) => {
            let objective = event.goal.objective.trim();
            let preview = (!objective.is_empty()).then(|| objective.to_string());
            preview_source("thread_goal_updated", preview)
        }
        _ => None,
    }
}

/// Read the SessionMetaLine from the head of a rollout file for reuse by
/// callers that need the session metadata (e.g. to derive a cwd for config).
///
/// Stops at the first kept record instead of collecting `HEAD_RECORD_LIMIT` of
/// them. `read_head_for_summary(..).first()` used to be decoded here, which made
/// this call parse up to nine more records after `session_meta`; on a large
/// rollout those are multi-megabyte conversation bodies, and the cold resume
/// path reads this head several times per request.
///
/// The accepted/rejected set is unchanged: `turn_context`/`compacted` envelopes
/// are skipped without decoding, other non-kept records are skipped after
/// decoding, and a leading `response_item` still fails exactly like the old
/// `first()`-must-be-`session_meta` check.
pub async fn read_session_meta_line(path: &Path) -> io::Result<SessionMetaLine> {
    use tokio::io::AsyncBufReadExt;

    let path = if path.is_dir() {
        crate::recorder::resolve_current_segment_path(path).await?
    } else {
        path.to_path_buf()
    };
    let file = tokio::fs::File::open(path.as_path()).await?;
    let mut reader = tokio::io::BufReader::with_capacity(64 * 1024, file);
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line).await?;
        if read == 0 {
            return Err(io::Error::other(format!(
                "rollout at {} is empty",
                path.display()
            )));
        }
        record_head_bytes(read);
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_skippable_head_envelope(trimmed) {
            continue;
        }
        record_head_record_decoded();
        let Ok(rollout_line) = serde_json::from_str::<RolloutLine>(trimmed) else {
            continue;
        };
        match rollout_line.item {
            RolloutItem::SessionMeta(session_meta_line) => return Ok(session_meta_line),
            RolloutItem::ResponseItem(_) => {
                return Err(io::Error::other(format!(
                    "rollout at {} does not start with session metadata",
                    path.display()
                )));
            }
            RolloutItem::Compacted(_) | RolloutItem::TurnContext(_) | RolloutItem::EventMsg(_) => {
                continue;
            }
        }
    }
}

async fn file_modified_time(path: &Path) -> io::Result<Option<OffsetDateTime>> {
    let meta = tokio::fs::metadata(path).await?;
    let modified = meta.modified().ok();
    let Some(modified) = modified else {
        return Ok(None);
    };
    let dt = OffsetDateTime::from(modified);
    Ok(truncate_to_millis(dt))
}

fn format_rfc3339(dt: OffsetDateTime) -> Option<String> {
    dt.format(&Rfc3339).ok()
}

fn truncate_to_millis(dt: OffsetDateTime) -> Option<OffsetDateTime> {
    let millis_nanos = (dt.nanosecond() / 1_000_000) * 1_000_000;
    dt.replace_nanosecond(millis_nanos).ok()
}

async fn find_thread_path_by_id_str_in_subdir(
    codex_home: &Path,
    subdir: &str,
    id_str: &str,
    state_db_ctx: Option<&dyn state_api::StateDbRuntime>,
) -> io::Result<Option<PathBuf>> {
    // Validate UUID format early.
    if Uuid::parse_str(id_str).is_err() {
        return Ok(None);
    }

    // Prefer DB lookup, then fall back to rollout file search.
    // TODO(jif): sqlite migration phase 1
    let archived_only = match subdir {
        SESSIONS_SUBDIR => Some(false),
        ARCHIVED_SESSIONS_SUBDIR => Some(true),
        _ => None,
    };
    let thread_id = ThreadId::from_string(id_str).ok();
    let mut fallback_reason = state_db_ctx.is_none().then_some("db_unavailable");
    if let Some(state_db_ctx) = state_db_ctx
        && let Some(thread_id) = thread_id
    {
        match state_db_ctx
            .find_rollout_path_by_id(thread_id, archived_only)
            .await
        {
            Ok(Some(db_path)) => {
                if tokio::fs::try_exists(&db_path).await.unwrap_or(false) {
                    match read_session_meta_line(&db_path).await {
                        Ok(meta_line) if meta_line.meta.id == thread_id => {
                            return Ok(Some(db_path));
                        }
                        Ok(meta_line) => {
                            tracing::error!(
                                "state db returned rollout path for thread {id_str} but file belongs to thread {}: {}",
                                meta_line.meta.id,
                                db_path.display()
                            );
                            tracing::warn!(
                                "state db discrepancy during find_thread_path_by_id_str_in_subdir: mismatched_db_path"
                            );
                            state::record_fallback(
                                "find_thread_path",
                                "mismatch",
                                /*telemetry_override*/ None,
                            );
                        }
                        Err(err) => {
                            // The DB path exists but we could not read its
                            // session_meta to verify ownership (corrupt/partial
                            // file, permissions, ...). We must NOT return this
                            // path as a fallback: it could belong to another
                            // thread. Fall through to file search, which also
                            // verifies ownership below.
                            tracing::debug!(
                                "state db returned rollout path for thread {id_str} that could not be verified: {}: {err}",
                                db_path.display()
                            );
                            state::record_fallback(
                                "find_thread_path",
                                "unverified_db_path",
                                /*telemetry_override*/ None,
                            );
                        }
                    }
                } else {
                    tracing::error!(
                        "state db returned stale rollout path for thread {id_str}: {}",
                        db_path.display()
                    );
                    tracing::warn!(
                        "state db discrepancy during find_thread_path_by_id_str_in_subdir: stale_db_path"
                    );
                    state::record_fallback(
                        "find_thread_path",
                        "stale_path",
                        /*telemetry_override*/ None,
                    );
                }
            }
            Ok(None) => fallback_reason = Some("missing_row"),
            Err(err) => {
                tracing::warn!(
                    "state db find_rollout_path_by_id failed during find_path_query: {err}"
                );
                fallback_reason = Some("db_error");
            }
        }
    }

    let mut root = codex_home.to_path_buf();
    root.push(subdir);
    if !root.exists() {
        // No directory to search and no verified DB path: return nothing rather
        // than an unverified path that might belong to another thread.
        return Ok(None);
    }
    // Ownership of any candidate path is verified against `session_meta.id`, so
    // we need the concrete id. `id_str` was already validated as a UUID above,
    // so this is a defensive guard rather than a reachable branch.
    let Some(thread_id) = thread_id else {
        return Ok(None);
    };
    // This is safe because we know the values are valid.
    #[allow(clippy::unwrap_used)]
    let limit = NonZero::new(1).unwrap();
    let options = file_search::FileSearchOptions {
        limit,
        compute_indices: false,
        respect_gitignore: false,
        ..Default::default()
    };

    let results = file_search::run(id_str, vec![root], options, /*cancel_flag*/ None)
        .map_err(|e| io::Error::other(format!("file search failed: {e}")))?;

    // File search can match the rollout container by name and normalize to its
    // current head segment, but a compacted head may carry a foreign
    // `session_meta.id` (a compaction-write defect). Verify ownership and, for a
    // directory layout whose head is foreign, recover to the container's base
    // `rollout.jsonl` if that one verifies. Never return an unverified path.
    let found = match results.matches.into_iter().next().map(|m| m.full_path()) {
        Some(path) => {
            let normalized = normalize_rollout_search_result(path).await;
            verify_thread_rollout_path(&normalized, thread_id).await
        }
        None => None,
    };
    if let Some(found_path) = found.as_ref() {
        tracing::debug!("state db missing rollout path for thread {id_str}");
        tracing::warn!(
            "state db discrepancy during find_thread_path_by_id_str_in_subdir: falling_back"
        );
        if let Some(reason) = fallback_reason {
            state::record_fallback("find_thread_path", reason, /*telemetry_override*/ None);
        }
        state_db::read_repair_rollout_path(
            state_db_ctx,
            Some(thread_id),
            archived_only,
            found_path.as_path(),
        )
        .await;
    }

    Ok(found)
}

/// Verify a file-search candidate for `thread_id`.
///
/// Only container directories and directory-layout segments are checked against
/// `session_meta.id` here. Flat rollout files are named by thread id, so a
/// file-search hit is a normal match: they are returned unchanged and their
/// leading `session_meta` record is validated downstream (e.g.
/// `read_leading_session_meta_line` surfaces and rejects a mismatched leading
/// id).
///
/// Directory-layout segments are different: the container name is shared across
/// segments, so a compacted head can carry a foreign `session_meta.id` (a
/// compaction-write defect) even though the container belongs to this thread.
/// For those, require the head to verify and otherwise recover to the
/// container's base `rollout.jsonl` when *it* verifies. Returns `None` when no
/// verified path can be found, so callers never receive a post-compaction
/// segment that belongs to another thread. Recovering to the base means callers
/// read history from before the compaction boundary; that is the intended
/// trade-off over returning another thread's file.
async fn verify_thread_rollout_path(path: &Path, thread_id: ThreadId) -> Option<PathBuf> {
    // File search can match the container directory itself when neither a
    // manifest head nor the base segment is resolvable. Verify its base segment;
    // if that is absent or foreign there is nothing safe to return.
    if tokio::fs::metadata(path)
        .await
        .map(|meta| meta.is_dir())
        .unwrap_or(false)
    {
        let base = layout::directory_base_segment_path(path);
        return match read_session_meta_line(&base).await {
            Ok(meta_line) if meta_line.meta.id == thread_id => Some(base),
            _ => None,
        };
    }

    if !layout::is_directory_layout_segment_path(path) {
        return Some(path.to_path_buf());
    }

    if let Ok(meta_line) = read_session_meta_line(path).await
        && meta_line.meta.id == thread_id
    {
        return Some(path.to_path_buf());
    }

    let parent = path.parent()?;
    let base = layout::directory_base_segment_path(parent);
    if base != path
        && let Ok(meta_line) = read_session_meta_line(&base).await
        && meta_line.meta.id == thread_id
    {
        return Some(base);
    }

    None
}

async fn normalize_rollout_search_result(path: PathBuf) -> PathBuf {
    if path
        .parent()
        .is_some_and(|parent| layout::parse_timestamp_uuid_from_rollout_path(parent).is_some())
    {
        return crate::recorder::resolve_current_segment_path(
            path.parent().unwrap_or_else(|| Path::new("")),
        )
        .await
        .unwrap_or(path);
    }

    let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
        return path;
    };
    let Some(base_stem) = file_name.strip_suffix(".segments.json") else {
        return crate::recorder::resolve_current_segment_path(path.as_path())
            .await
            .unwrap_or(path);
    };
    let base_path = path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(format!("{base_stem}.jsonl"));
    crate::recorder::resolve_current_segment_path(base_path.as_path())
        .await
        .unwrap_or(base_path)
}

/// Locate a recorded thread rollout file by its UUID string using the existing
/// paginated listing implementation. Returns `Ok(Some(path))` if found, `Ok(None)` if not present
/// or the id is invalid.
pub async fn find_thread_path_by_id_str(
    codex_home: &Path,
    id_str: &str,
    state_db_ctx: Option<&dyn state_api::StateDbRuntime>,
) -> io::Result<Option<PathBuf>> {
    find_thread_path_by_id_str_in_subdir(codex_home, SESSIONS_SUBDIR, id_str, state_db_ctx).await
}

/// Locate an archived thread rollout file by its UUID string.
pub async fn find_archived_thread_path_by_id_str(
    codex_home: &Path,
    id_str: &str,
    state_db_ctx: Option<&dyn state_api::StateDbRuntime>,
) -> io::Result<Option<PathBuf>> {
    find_thread_path_by_id_str_in_subdir(codex_home, ARCHIVED_SESSIONS_SUBDIR, id_str, state_db_ctx)
        .await
}

/// Extract the `YYYY/MM/DD` directory components from a rollout filename.
pub fn rollout_date_parts(file_name: &OsStr) -> Option<(String, String, String)> {
    let name = file_name.to_string_lossy();
    let date = name.strip_prefix("rollout-")?.get(..10)?;
    let year = date.get(..4)?.to_string();
    let month = date.get(5..7)?.to_string();
    let day = date.get(8..10)?.to_string();
    Some((year, month, day))
}
