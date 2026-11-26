use std::collections::HashMap;
use std::collections::HashSet;
use std::path::PathBuf;

use protocol::ThreadId;
use protocol::subscriptions::PersistedSubscription;
use rollout::RolloutConfig;
use rollout::RolloutRecorder;
use rollout::StateDbHandle;
use rollout::find_thread_names_by_ids;
use rollout::parse_cursor;

use super::LocalThreadStore;
use super::helpers::stored_thread_from_rollout_item;
use super::metadata::ThreadMetadataOverlay;
use super::read_thread;
use crate::ListThreadsParams;
use crate::SortDirection;
use crate::StoredThread;
use crate::ThreadPage;
use crate::ThreadSortKey;
use crate::ThreadStoreError;
use crate::ThreadStoreResult;

pub(super) async fn list_threads(
    store: &LocalThreadStore,
    params: ListThreadsParams,
) -> ThreadStoreResult<ThreadPage> {
    let cursor = params
        .cursor
        .as_deref()
        .map(|cursor| {
            parse_cursor(cursor).ok_or_else(|| ThreadStoreError::InvalidRequest {
                message: format!("invalid cursor: {cursor}"),
            })
        })
        .transpose()?;
    let sort_key = match params.sort_key {
        ThreadSortKey::CreatedAt => rollout::ThreadSortKey::CreatedAt,
        ThreadSortKey::UpdatedAt => rollout::ThreadSortKey::UpdatedAt,
    };
    let sort_direction = match params.sort_direction {
        SortDirection::Asc => rollout::SortDirection::Asc,
        SortDirection::Desc => rollout::SortDirection::Desc,
    };
    let state_db = store.state_db().await;
    let rollout_config = RolloutConfig {
        codex_home: store.config.codex_home.clone(),
        sqlite_home: store.config.sqlite_home.clone(),
        cwd: store.config.codex_home.clone(),
        model_provider_id: store.config.default_model_provider_id.clone(),
        generate_memories: false,
    };
    let page = list_rollout_threads(
        state_db.clone(),
        &rollout_config,
        store.config.default_model_provider_id.as_str(),
        &params,
        cursor.as_ref(),
        sort_key,
        sort_direction,
    )
    .await?;

    let next_cursor = page
        .next_cursor
        .as_ref()
        .and_then(|cursor| serde_json::to_value(cursor).ok())
        .and_then(|value| value.as_str().map(str::to_owned));
    let mut items = page
        .items
        .into_iter()
        .filter_map(|item| {
            stored_thread_from_rollout_item(
                item,
                params.archived,
                store.config.default_model_provider_id.as_str(),
            )
        })
        .collect::<Vec<_>>();

    apply_listing_metadata_overlays(
        store,
        &mut items,
        state_db.as_ref(),
        params.use_state_db_only,
    )
    .await;

    Ok(ThreadPage { items, next_cursor })
}

async fn apply_listing_metadata_overlays(
    store: &LocalThreadStore,
    items: &mut [StoredThread],
    state_db: Option<&StateDbHandle>,
    use_state_db_only: bool,
) {
    if items.is_empty() {
        return;
    }
    let mut metadata_overlays = HashMap::<ThreadId, ThreadMetadataOverlay>::new();
    if !use_state_db_only {
        let thread_ids = items
            .iter()
            .map(|thread| thread.thread_id)
            .collect::<HashSet<_>>();
        metadata_overlays.reserve(thread_ids.len());
        if let Some(state_db_ctx) = state_db {
            for &thread_id in &thread_ids {
                let Ok(Some(metadata)) = state_db_ctx.get_thread(thread_id).await else {
                    continue;
                };
                metadata_overlays
                    .insert(thread_id, ThreadMetadataOverlay::from_metadata(&metadata));
            }
        }
    }
    let missing_name_ids = items
        .iter()
        .filter(|thread| thread.name.is_none())
        .map(|thread| thread.thread_id)
        .collect::<HashSet<_>>();
    if let Ok(legacy_names) =
        find_thread_names_by_ids(store.config.codex_home.as_path(), &missing_name_ids).await
    {
        for (thread_id, title) in legacy_names {
            metadata_overlays
                .entry(thread_id)
                .and_modify(|overlay| overlay.fill_legacy_title_if_absent(title.clone()))
                .or_insert_with(|| ThreadMetadataOverlay::legacy_title(title));
        }
    }
    for thread in items {
        let Some(overlay) = metadata_overlays.remove(&thread.thread_id) else {
            continue;
        };
        overlay.apply_to_thread(thread);
    }
}

pub(super) async fn list_thread_ids_with_active_subscriptions(
    store: &LocalThreadStore,
) -> ThreadStoreResult<Vec<ThreadId>> {
    let mut thread_ids = Vec::new();
    let mut seen = HashSet::<ThreadId>::new();
    let mut authoritative_subscription_ids = HashSet::<ThreadId>::new();
    let state_db_ctx = store.state_db().await;
    if let Some(state_db_ctx) = state_db_ctx.as_ref() {
        let subscription_states = state_db_ctx
            .list_thread_subscription_states()
            .await
            .map_err(|err| ThreadStoreError::Internal {
                message: format!("failed to list thread subscription states from state db: {err}"),
            })?;
        for (thread_id, has_active_subscriptions) in subscription_states {
            authoritative_subscription_ids.insert(thread_id);
            if has_active_subscriptions && seen.insert(thread_id) {
                thread_ids.push(thread_id);
            }
        }
    }

    let candidates = subscription_scan_candidates(store, &authoritative_subscription_ids).await?;
    // Each scan is a whole-file read; running them serially leaves the blocking
    // pool idle one file at a time. Bounded concurrency keeps the same work and
    // the same result order while overlapping the reads.
    let scanned = scan_rollout_subscriptions_bounded(store, candidates).await?;
    for (thread_id, subscriptions) in scanned {
        if subscriptions
            .as_ref()
            .is_some_and(|subscriptions| !subscriptions.is_empty())
            && seen.insert(thread_id)
        {
            thread_ids.push(thread_id);
        }
    }

    Ok(thread_ids)
}

/// Collects `(thread_id, rollout_path)` for every non-archived thread that has
/// no authoritative SQLite subscription snapshot, in listing order.
///
/// This mirrors the thread listing's selection and ordering exactly — same
/// containers, same `updated_at`-desc/uuid-desc tie-break, same "a rollout with
/// no `session_meta` in its head is not a listable thread" rule — but reads only
/// the first `session_meta` of each head instead of the full head summary.
///
/// The state DB page cannot replace this: forked rollouts can share one head
/// file across several DB rows, and a row's id can differ from the id in that
/// file's `session_meta`, so the DB page neither matches the listing's id set
/// nor its order.
async fn subscription_scan_candidates(
    store: &LocalThreadStore,
    authoritative_subscription_ids: &HashSet<ThreadId>,
) -> ThreadStoreResult<Vec<(ThreadId, PathBuf)>> {
    let root = store.config.codex_home.join(rollout::SESSIONS_SUBDIR);
    let candidates = rollout::list_rollout_candidates(root.as_path())
        .await
        .map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to enumerate rollout candidates: {err}"),
        })?;

    let mut selected = Vec::with_capacity(candidates.len());
    for candidate in candidates {
        let thread_id = match rollout::read_head_thread_id(candidate.path.as_path()).await {
            Ok(Some(thread_id)) => thread_id,
            // No `session_meta` in the head: the listing drops this rollout, and
            // there is nothing to restore a subscription for.
            Ok(None) => continue,
            // An unreadable head is also not a listable thread. The previous
            // implementation reached the same outcome by treating a failed head
            // read as an empty summary and dropping the item, so keep that
            // behavior instead of failing the whole enumeration.
            Err(err) => {
                tracing::debug!(
                    path = %candidate.path.display(),
                    "skipping unreadable rollout head during subscription enumeration: {err}"
                );
                continue;
            }
        };
        if authoritative_subscription_ids.contains(&thread_id) {
            continue;
        }
        selected.push((thread_id, candidate.path));
    }
    Ok(selected)
}

/// How many rollout files the startup subscription enumeration reads at once.
///
/// Each scan is a full-file read whose cost is per-line buffer bookkeeping, not
/// disk latency, so overlapping a few reads is what removes the stall; beyond
/// this the win flattens. Kept equal to `STARTUP_SUBSCRIPTION_RESTORE_CONCURRENCY`
/// in app-server, which bounds the restore work this feeds; the two are
/// separate constants in separate crates, so keep them in sync by hand.
const SUBSCRIPTION_SCAN_CONCURRENCY: usize = 8;

// A zero width would make the scan loop spawn nothing and silently return no
// subscriptions. Assert it at compile time so it also holds in release, where a
// `debug_assert!` would be compiled out.
const _: () = assert!(SUBSCRIPTION_SCAN_CONCURRENCY > 0);

/// Scans `candidates` with a bounded sliding window, returning results in input
/// order so the caller's thread-id ordering stays identical to a serial scan.
///
/// The window is kept full (a finished scan is replaced immediately) rather
/// than processed in fixed chunks: the per-line buffer/`contains` work is CPU
/// bound, and chunking lets the tail of each chunk run under-filled.
///
/// Two visible differences from a serial scan, both only on failure: the
/// reported error is the first *completed* failure rather than the first in
/// page order (still a `ThreadStoreError::Internal`), and a panicking scan
/// surfaces as `Internal` instead of unwinding the caller.
async fn scan_rollout_subscriptions_bounded(
    store: &LocalThreadStore,
    candidates: Vec<(ThreadId, PathBuf)>,
) -> ThreadStoreResult<Vec<(ThreadId, Option<Vec<PersistedSubscription>>)>> {
    let mut tasks = tokio::task::JoinSet::new();
    let mut remaining = candidates.into_iter().enumerate();
    // `LocalThreadStore` is a cheap clone (shared Arcs); each task needs its own
    // handle because `JoinSet::spawn` requires `'static`.
    let store = store.clone();
    for _ in 0..SUBSCRIPTION_SCAN_CONCURRENCY {
        let Some((offset, (thread_id, path))) = remaining.next() else {
            break;
        };
        tasks.spawn(scan_one_subscription_rollout(
            store.clone(),
            offset,
            thread_id,
            path,
        ));
    }
    // Completion order is not input order, so collect by offset and sort once.
    let mut scanned = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        let joined = joined.map_err(|err| ThreadStoreError::Internal {
            message: format!("failed to join rollout subscription scan: {err}"),
        })?;
        scanned.push(joined?);
        if let Some((offset, (thread_id, path))) = remaining.next() {
            tasks.spawn(scan_one_subscription_rollout(
                store.clone(),
                offset,
                thread_id,
                path,
            ));
        }
    }
    scanned.sort_by_key(|(offset, _, _)| *offset);
    Ok(scanned
        .into_iter()
        .map(|(_, thread_id, subscriptions)| (thread_id, subscriptions))
        .collect())
}

async fn scan_one_subscription_rollout(
    store: LocalThreadStore,
    offset: usize,
    thread_id: ThreadId,
    path: PathBuf,
) -> ThreadStoreResult<(usize, ThreadId, Option<Vec<PersistedSubscription>>)> {
    let subscriptions =
        read_thread::latest_thread_subscriptions_from_rollout_path_tracked(&store, path.as_path())
            .await?;
    Ok((offset, thread_id, subscriptions))
}

async fn list_rollout_threads(
    state_db: Option<rollout::StateDbHandle>,
    config: &RolloutConfig,
    default_model_provider_id: &str,
    params: &ListThreadsParams,
    cursor: Option<&rollout::Cursor>,
    sort_key: rollout::ThreadSortKey,
    sort_direction: rollout::SortDirection,
) -> ThreadStoreResult<rollout::ThreadsPage> {
    let page = if params.use_state_db_only && params.archived {
        RolloutRecorder::list_archived_threads_from_state_db(
            state_db,
            config,
            params.page_size,
            cursor,
            sort_key,
            sort_direction,
            params.allowed_sources.as_slice(),
            params.model_providers.as_deref(),
            params.cwd_filters.as_deref(),
            default_model_provider_id,
            params.search_term.as_deref(),
        )
        .await
    } else if params.use_state_db_only {
        RolloutRecorder::list_threads_from_state_db(
            state_db,
            config,
            params.page_size,
            cursor,
            sort_key,
            sort_direction,
            params.allowed_sources.as_slice(),
            params.model_providers.as_deref(),
            params.cwd_filters.as_deref(),
            default_model_provider_id,
            params.search_term.as_deref(),
        )
        .await
    } else if params.archived {
        RolloutRecorder::list_archived_threads(
            state_db,
            config,
            params.page_size,
            cursor,
            sort_key,
            sort_direction,
            params.allowed_sources.as_slice(),
            params.model_providers.as_deref(),
            params.cwd_filters.as_deref(),
            default_model_provider_id,
            params.search_term.as_deref(),
        )
        .await
    } else {
        RolloutRecorder::list_threads(
            state_db,
            config,
            params.page_size,
            cursor,
            sort_key,
            sort_direction,
            params.allowed_sources.as_slice(),
            params.model_providers.as_deref(),
            params.cwd_filters.as_deref(),
            default_model_provider_id,
            params.search_term.as_deref(),
        )
        .await
    };
    page.map_err(|err| ThreadStoreError::Internal {
        message: format!("failed to list threads: {err}"),
    })
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadLifecycleActiveFlag;
    use protocol::protocol::ThreadLifecycleStatus;
    use protocol::protocol::ThreadLifecycleWaitReason;
    use protocol::protocol::ThreadSource;
    use std::fs;
    use tempfile::TempDir;
    use uuid::Uuid;

    use super::*;
    use crate::ThreadStore;
    use crate::local::LocalThreadStore;
    use crate::local::test_support::test_config;
    use crate::local::test_support::write_archived_session_file;
    use crate::local::test_support::write_session_file;
    use crate::local::test_support::write_session_file_with;

    #[tokio::test]
    async fn list_threads_uses_default_provider_when_rollout_omits_provider() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        write_session_file_with(
            home.path(),
            home.path().join("sessions/2025/01/03"),
            "2025-01-03T12-00-00",
            Uuid::from_u128(102),
            "Hello from user",
            /*model_provider*/ None,
        )
        .expect("session file");

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect("thread listing");

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].model_provider, "test-provider");
    }

    #[tokio::test]
    async fn list_threads_applies_sqlite_agent_metadata_to_rollout_summaries() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(104);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path,
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        builder.agent_nickname = Some("atlas".to_string());
        builder.agent_role = Some("explorer".to_string());
        builder.agent_path = Some("/root/atlas".to_string());
        let metadata = builder.build(config.default_model_provider_id.as_str());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect("thread listing");

        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].thread_id, thread_id);
        assert_eq!(page.items[0].agent_nickname.as_deref(), Some("atlas"));
        assert_eq!(page.items[0].agent_role.as_deref(), Some("explorer"));
        assert_eq!(page.items[0].agent_path.as_deref(), Some("/root/atlas"));
    }

    #[tokio::test]
    async fn list_threads_preserves_sqlite_title_search_results() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let uuid = Uuid::from_u128(103);
        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        let rollout_path = home.path().join("rollout-title-search.jsonl");
        fs::write(&rollout_path, "").expect("placeholder rollout file");

        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");
        let created_at = Utc::now();
        let mut builder = state::ThreadMetadataBuilder::new(
            thread_id,
            rollout_path,
            created_at,
            SessionSource::Cli,
        );
        builder.model_provider = Some(config.default_model_provider_id.clone());
        builder.cwd = home.path().to_path_buf();
        builder.cli_version = Some("test_version".to_string());
        let mut metadata = builder.build(config.default_model_provider_id.as_str());
        metadata.title = "needle title".to_string();
        metadata.first_user_message = Some("plain preview".to_string());
        metadata.preview = metadata.first_user_message.clone();
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("state db upsert should succeed");

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: Some("needle".to_string()),
                use_state_db_only: true,
            })
            .await
            .expect("thread listing");

        let ids = page
            .items
            .iter()
            .map(|item| item.thread_id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec![thread_id]);
        assert_eq!(
            page.items[0].first_user_message.as_deref(),
            Some("plain preview")
        );
    }

    #[tokio::test]
    async fn list_threads_projects_only_durably_initialized_titles() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");

        let title = "First accepted Chat message";
        let initialized_id =
            ThreadId::from_string(&Uuid::from_u128(104).to_string()).expect("valid thread id");
        let uninitialized_id =
            ThreadId::from_string(&Uuid::from_u128(105).to_string()).expect("valid thread id");
        let blank_id =
            ThreadId::from_string(&Uuid::from_u128(106).to_string()).expect("valid thread id");
        let archived_id =
            ThreadId::from_string(&Uuid::from_u128(107).to_string()).expect("valid thread id");

        for (thread_id, filename) in [
            (initialized_id, "rollout-initialized-title.jsonl"),
            (uninitialized_id, "rollout-legacy-preview-title.jsonl"),
        ] {
            let rollout_path = home.path().join(filename);
            fs::write(&rollout_path, "").expect("placeholder rollout file");
            let mut builder = state::ThreadMetadataBuilder::new(
                thread_id,
                rollout_path,
                Utc::now(),
                SessionSource::Cli,
            );
            builder.model_provider = Some(config.default_model_provider_id.clone());
            builder.cwd = home.path().to_path_buf();
            builder.cli_version = Some("test_version".to_string());
            builder.root_thread_mode = Some(protocol::protocol::RootThreadMode::Chat);
            let mut metadata = builder.build(config.default_model_provider_id.as_str());
            metadata.title = title.to_string();
            metadata.first_user_message = Some(title.to_string());
            metadata.preview = metadata.first_user_message.clone();
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("state db upsert should succeed");
        }
        assert!(
            runtime
                .set_thread_title_if_absent(initialized_id, title)
                .await
                .expect("initial title should be durably initialized")
        );
        let mut blank_builder = state::ThreadMetadataBuilder::new(
            blank_id,
            home.path().join("missing-blank-rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        );
        blank_builder.model_provider = Some(config.default_model_provider_id.clone());
        blank_builder.cwd = home.path().to_path_buf();
        blank_builder.cli_version = Some("test_version".to_string());
        let mut blank_metadata = blank_builder.build(config.default_model_provider_id.as_str());
        blank_metadata.title = "  ".to_string();
        blank_metadata.title_initialized = true;
        runtime
            .upsert_thread(&blank_metadata)
            .await
            .expect("blank initialized metadata should persist");

        let mut archived_builder = state::ThreadMetadataBuilder::new(
            archived_id,
            home.path().join("missing-archived-rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        );
        archived_builder.model_provider = Some(config.default_model_provider_id.clone());
        archived_builder.cwd = home.path().to_path_buf();
        archived_builder.cli_version = Some("test_version".to_string());
        let mut archived_metadata =
            archived_builder.build(config.default_model_provider_id.as_str());
        archived_metadata.title = title.to_string();
        archived_metadata.title_initialized = true;
        archived_metadata.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&archived_metadata)
            .await
            .expect("archived initialized metadata should persist");

        rollout::append_thread_name(home.path(), initialized_id, "legacy title")
            .await
            .expect("append conflicting legacy name");

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: true,
            })
            .await
            .expect("thread listing");

        let initialized = page
            .items
            .iter()
            .find(|thread| thread.thread_id == initialized_id)
            .expect("initialized thread");
        assert_eq!(initialized.preview, title);
        assert_eq!(initialized.name.as_deref(), Some(title));
        let blank = page
            .items
            .iter()
            .find(|thread| thread.thread_id == blank_id)
            .expect("blank initialized thread");
        assert_eq!(blank.name, None);

        let legacy_uninitialized = page
            .items
            .iter()
            .find(|thread| thread.thread_id == uninitialized_id)
            .expect("legacy uninitialized thread");
        assert_eq!(legacy_uninitialized.preview, title);
        assert_eq!(legacy_uninitialized.name, None);

        rollout::append_thread_name(home.path(), uninitialized_id, title)
            .await
            .expect("append explicit legacy name");
        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: true,
            })
            .await
            .expect("thread listing with legacy name");
        let legacy_named = page
            .items
            .iter()
            .find(|thread| thread.thread_id == uninitialized_id)
            .expect("legacy named thread");
        assert_eq!(legacy_named.name.as_deref(), Some(title));

        let archived_page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: true,
                search_term: None,
                use_state_db_only: true,
            })
            .await
            .expect("archived thread listing");
        assert_eq!(archived_page.items.len(), 1);
        assert_eq!(archived_page.items[0].thread_id, archived_id);
        assert_eq!(archived_page.items[0].name.as_deref(), Some(title));
    }

    #[tokio::test]
    async fn state_db_only_list_preserves_persisted_lifecycle_statuses() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let runtime = state::StateRuntime::init(
            home.path().to_path_buf(),
            config.default_model_provider_id.clone(),
        )
        .await
        .expect("state db should initialize");
        let store = LocalThreadStore::new(config.clone(), Some(runtime.clone()));
        runtime
            .mark_backfill_complete(/*last_watermark*/ None)
            .await
            .expect("backfill should be complete");

        let active = ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        };
        let waiting = ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Child,
        };
        let completed = ThreadLifecycleStatus::completed(Some("done".to_string()));
        let cases = [
            (Uuid::from_u128(201), Some(active.clone())),
            (Uuid::from_u128(202), Some(waiting.clone())),
            (Uuid::from_u128(203), Some(completed.clone())),
            (Uuid::from_u128(204), None),
        ];

        for (index, (uuid, status)) in cases.iter().enumerate() {
            let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
            let rollout_path = home.path().join(format!("rollout-status-{index}.jsonl"));
            fs::write(&rollout_path, "").expect("placeholder rollout file");
            let mut builder = state::ThreadMetadataBuilder::new(
                thread_id,
                rollout_path,
                Utc::now(),
                SessionSource::Cli,
            );
            builder.thread_source = Some(ThreadSource::User);
            builder.model_provider = Some(config.default_model_provider_id.clone());
            builder.cwd = home.path().to_path_buf();
            builder.cli_version = Some("test_version".to_string());
            let metadata = builder.build(config.default_model_provider_id.as_str());
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("state db upsert should succeed");
            if let Some(status) = status.as_ref() {
                runtime
                    .set_thread_status(thread_id, Some(status))
                    .await
                    .expect("thread status should persist");
            }
        }

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: Some(Vec::new()),
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: true,
            })
            .await
            .expect("thread listing");

        let status_for = |uuid: Uuid| {
            let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
            page.items
                .iter()
                .find(|item| item.thread_id == thread_id)
                .and_then(|item| item.thread_status.clone())
        };
        assert_eq!(status_for(Uuid::from_u128(201)), Some(active));
        assert_eq!(status_for(Uuid::from_u128(202)), Some(waiting));
        assert_eq!(status_for(Uuid::from_u128(203)), Some(completed));
        assert_eq!(status_for(Uuid::from_u128(204)), None);
    }

    #[tokio::test]
    async fn list_threads_selects_active_or_archived_collection() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);
        let active_uuid = Uuid::from_u128(105);
        let archived_uuid = Uuid::from_u128(106);
        write_session_file(home.path(), "2025-01-03T12-00-00", active_uuid)
            .expect("active session file");
        write_archived_session_file(home.path(), "2025-01-03T13-00-00", archived_uuid)
            .expect("archived session file");

        let active = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect("active listing");
        let archived = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: true,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect("archived listing");

        let active_id = ThreadId::from_string(&active_uuid.to_string()).expect("valid thread id");
        let archived_id =
            ThreadId::from_string(&archived_uuid.to_string()).expect("valid thread id");
        assert_eq!(
            active
                .items
                .iter()
                .map(|item| item.thread_id)
                .collect::<Vec<_>>(),
            vec![active_id]
        );
        assert_eq!(
            archived
                .items
                .iter()
                .map(|item| item.thread_id)
                .collect::<Vec<_>>(),
            vec![archived_id]
        );
        assert_eq!(active.items[0].archived_at, None);
        assert_eq!(
            archived.items[0].archived_at,
            Some(archived.items[0].updated_at)
        );
    }

    #[tokio::test]
    async fn list_threads_returns_local_rollout_summary() {
        let home = TempDir::new().expect("temp dir");
        let config = test_config(home.path());
        let store = LocalThreadStore::new(config, /*state_db*/ None);
        let uuid = Uuid::from_u128(101);
        let path =
            write_session_file(home.path(), "2025-01-03T12-00-00", uuid).expect("session file");

        let page = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: None,
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: vec![SessionSource::Cli],
                model_providers: Some(vec!["test-provider".to_string()]),
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect("thread listing");

        let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
        assert_eq!(page.next_cursor, None);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].thread_id, thread_id);
        assert_eq!(page.items[0].rollout_path, Some(path));
        assert_eq!(page.items[0].preview, "Hello from user");
        assert_eq!(
            page.items[0].first_user_message.as_deref(),
            Some("Hello from user")
        );
        assert_eq!(page.items[0].model_provider, "test-provider");
        assert_eq!(page.items[0].cli_version, "test_version");
        assert_eq!(page.items[0].source, SessionSource::Cli);
    }

    #[tokio::test]
    async fn list_threads_rejects_invalid_cursor() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);

        let err = store
            .list_threads(ListThreadsParams {
                page_size: 10,
                cursor: Some("not-a-cursor".to_string()),
                sort_key: ThreadSortKey::CreatedAt,
                sort_direction: SortDirection::Desc,
                allowed_sources: Vec::new(),
                model_providers: None,
                cwd_filters: None,
                archived: false,
                search_term: None,
                use_state_db_only: false,
            })
            .await
            .expect_err("invalid cursor should fail");

        assert!(matches!(err, ThreadStoreError::InvalidRequest { .. }));
    }

    /// The bounded scan must report results in input order even though tasks
    /// finish out of order, because the caller pushes ids in that order.
    ///
    /// Candidate 0 is the largest file (slowest scan) and candidate 1 is the
    /// smallest, so completion order is 1, 2, 0 — the opposite of input order
    /// in the first two slots. A missing `sort_by_key(offset)` would surface as
    /// a permuted result here.
    #[tokio::test]
    async fn scan_rollout_subscriptions_bounded_preserves_input_order() {
        let home = TempDir::new().expect("temp dir");
        let store = LocalThreadStore::new(test_config(home.path()), /*state_db*/ None);

        let subscriptions = vec![PersistedSubscription::Schedule {
            subscription_id: "ordered".to_string(),
            schedule: protocol::subscriptions::ScheduleSpec::EveryInterval {
                interval_ms: 60_000,
            },
            label: None,
            message: None,
        }];
        let mut candidates = Vec::new();
        for (uuid, ts, padding) in [
            (Uuid::from_u128(351), "2025-01-03T23-00-00", 400_000usize),
            (Uuid::from_u128(352), "2025-01-03T23-10-00", 0),
            (Uuid::from_u128(353), "2025-01-03T23-20-00", 100_000),
        ] {
            let thread_id = ThreadId::from_string(&uuid.to_string()).expect("valid thread id");
            let path = write_session_file(home.path(), ts, uuid).expect("session file");
            if padding > 0 {
                use std::io::Write as _;
                let filler = format!(
                    r#"{{"timestamp":"{ts}","type":"event_msg","payload":{{"type":"token_count","padding":"{}"}}}}"#,
                    "p".repeat(padding)
                );
                let mut file = std::fs::OpenOptions::new()
                    .append(true)
                    .open(path.as_path())
                    .expect("open session file");
                writeln!(file, "{filler}").expect("append filler");
            }
            let mut meta = rollout::read_session_meta_line(path.as_path())
                .await
                .expect("session metadata");
            assert_eq!(meta.meta.id, thread_id);
            meta.meta.subscriptions = Some(subscriptions.clone());
            rollout::append_rollout_item_to_path(
                path.as_path(),
                &protocol::protocol::RolloutItem::SessionMeta(meta),
            )
            .await
            .expect("snapshot should be written");
            candidates.push((thread_id, path));
        }

        let scanned = scan_rollout_subscriptions_bounded(&store, candidates.clone())
            .await
            .expect("bounded scan should succeed");
        let ids = scanned
            .iter()
            .map(|(thread_id, _)| *thread_id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            candidates
                .iter()
                .map(|(thread_id, _)| *thread_id)
                .collect::<Vec<_>>(),
            "results must stay in input order"
        );
        assert!(
            scanned
                .iter()
                .all(|(_, subscriptions)| subscriptions.as_ref().is_some_and(|s| !s.is_empty()))
        );
    }
}
