use super::*;
use crate::SortDirection;
use protocol::protocol::EventMsg;
use protocol::protocol::ThreadLifecycleStatus;
use protocol::protocol::ThreadSkill;
use protocol::subscriptions::PersistedSubscription;
use sqlx::Executor;
use state_api::AgentDeletionAdmission;
use state_api::AgentDeletionState;
#[cfg(any(test, feature = "test-support"))]
use std::collections::HashSet;
use std::sync::atomic::Ordering;

const DYNAMIC_TOOLS_INSERT_CHUNK_SIZE: usize = 100;
const AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE: usize = 100;
#[cfg(any(test, feature = "test-support"))]
const AGENT_DELETION_EXTENSION_INSERT_CHUNK_SIZE: usize = 100;
const AGENT_DELETION_STATES_UPSERT_CHUNK_SIZE: usize = 100;
const DELETED_TOMBSTONES_UPSERT_CHUNK_SIZE: usize = 100;
const THREAD_SUBTREE_DELETE_CHUNK_SIZE: usize = 100;
const THREAD_SKILLS_INSERT_CHUNK_SIZE: usize = 100;
const THREAD_BATCH_SELECT_CHUNK_SIZE: usize = 100;

#[path = "threads_agent_deletion.rs"]
mod threads_agent_deletion;

async fn get_thread_with_executor<'e, E>(
    executor: E,
    id: ThreadId,
) -> anyhow::Result<Option<crate::ThreadMetadata>>
where
    E: Executor<'e, Database = Sqlite>,
{
    let mut builder = QueryBuilder::<Sqlite>::new("");
    push_thread_select_columns(&mut builder);
    builder.push(" FROM threads WHERE threads.id = ");
    builder.push_bind(id.to_string());
    let row = builder.build().fetch_optional(executor).await?;
    row.map(|row| ThreadRow::try_from_row(&row).and_then(ThreadMetadata::try_from))
        .transpose()
}

impl StateRuntime {
    pub async fn get_thread(&self, id: ThreadId) -> anyhow::Result<Option<crate::ThreadMetadata>> {
        get_thread_with_executor(self.pool.as_ref(), id).await
    }

    /// Batch lookup of thread metadata rows by id.
    ///
    /// Ids without a row are omitted. A row that cannot be decoded is logged
    /// and skipped instead of failing the whole batch, matching the per-id
    /// callers that skip an unreadable row while keeping the others.
    pub async fn get_threads(
        &self,
        ids: &[ThreadId],
    ) -> anyhow::Result<Vec<crate::ThreadMetadata>> {
        let mut metadata = Vec::with_capacity(ids.len());
        for chunk in ids.chunks(THREAD_BATCH_SELECT_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new("");
            push_thread_select_columns(&mut builder);
            builder.push(" FROM threads WHERE threads.id IN (");
            {
                let mut separated = builder.separated(", ");
                for id in chunk {
                    separated.push_bind(id.to_string());
                }
            }
            builder.push(")");
            let rows = builder.build().fetch_all(self.pool.as_ref()).await?;
            for row in rows {
                match ThreadRow::try_from_row(&row).and_then(crate::ThreadMetadata::try_from) {
                    Ok(row_metadata) => metadata.push(row_metadata),
                    Err(err) => {
                        tracing::warn!(
                            "failed to decode thread metadata row during batch lookup: {err}"
                        );
                    }
                }
            }
        }
        Ok(metadata)
    }

    pub async fn update_thread_rollout_path(
        &self,
        thread_id: ThreadId,
        rollout_path: &Path,
    ) -> anyhow::Result<()> {
        sqlx::query(
            r#"
UPDATE threads
SET rollout_path = ?
WHERE id = ? AND rollout_path != ?
            "#,
        )
        .bind(rollout_path.display().to_string())
        .bind(thread_id.to_string())
        .bind(rollout_path.display().to_string())
        .execute(self.pool.as_ref())
        .await?;
        Ok(())
    }

    pub async fn update_thread_metadata_atomic<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<
            dyn FnOnce(Option<crate::ThreadMetadata>) -> crate::ThreadMetadata + Send + 'a,
        >,
    ) -> anyhow::Result<()> {
        let mut transaction = begin_immediate(&self.pool).await?;
        let existing = get_thread_with_executor(&mut *transaction, thread_id).await?;
        let metadata = update(existing);
        self.upsert_thread_with_executor(&mut *transaction, &metadata, None)
            .await?;
        transaction.commit().await?;
        Ok(())
    }

    /// Atomically read the current metadata, apply `update`, upsert the
    /// result, and write the supplied follow-up rows in one IMMEDIATE
    /// transaction.
    ///
    /// `memory_mode`, `dynamic_tools`, and `skills` follow patch presence
    /// semantics: `None` leaves the stored value untouched. The thread upsert
    /// runs before the follow-up rows so foreign keys are satisfied.
    pub async fn update_thread_metadata_atomic_with_followups<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<
            dyn FnOnce(Option<crate::ThreadMetadata>) -> crate::ThreadMetadata + Send + 'a,
        >,
        memory_mode: Option<&'a str>,
        dynamic_tools: Option<&'a [DynamicToolSpec]>,
        skills: Option<&'a [ThreadSkill]>,
    ) -> anyhow::Result<()> {
        let serialized_tools = serialize_dynamic_tools(dynamic_tools)?;
        let serialized_skills = serialize_thread_skills(skills)?;
        let mut transaction = begin_immediate(&self.pool).await?;
        let existing = get_thread_with_executor(&mut *transaction, thread_id).await?;
        let metadata = update(existing);
        self.upsert_thread_with_executor(&mut *transaction, &metadata, None)
            .await?;
        if let Some(memory_mode) = memory_mode {
            self.set_thread_memory_mode_with_executor(
                &mut *transaction,
                thread_id,
                memory_mode,
            )
            .await?;
        }
        if let Some(serialized_tools) = serialized_tools {
            insert_dynamic_tools(&mut *transaction, thread_id, &serialized_tools).await?;
        }
        if skills.is_some() {
            replace_thread_skills(&mut *transaction, thread_id, &serialized_skills).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    pub async fn update_thread_metadata_atomic_if<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<
            dyn FnOnce(Option<crate::ThreadMetadata>) -> Option<crate::ThreadMetadata> + Send + 'a,
        >,
    ) -> anyhow::Result<state_api::ThreadMetadataAtomicWrite> {
        let mut transaction = begin_immediate(&self.pool).await?;
        let existing = get_thread_with_executor(&mut *transaction, thread_id).await?;
        let existed = existing.is_some();
        let Some(metadata) = update(existing) else {
            transaction.commit().await?;
            return Ok(if existed {
                state_api::ThreadMetadataAtomicWrite::Unchanged
            } else {
                state_api::ThreadMetadataAtomicWrite::Missing
            });
        };
        self.upsert_thread_with_executor(&mut *transaction, &metadata, None)
            .await?;
        transaction.commit().await?;
        Ok(state_api::ThreadMetadataAtomicWrite::Written)
    }

    /// Atomically read the current metadata, apply `update`, upsert the
    /// result, and write `memory_mode` in a single IMMEDIATE transaction.
    ///
    /// Reconcile/backfill callers need both facts to land together: writing
    /// them in two transactions can leave a row with new metadata and a stale
    /// `memory_mode` when the second write fails.
    pub async fn update_thread_metadata_atomic_if_with_memory_mode<'a>(
        &'a self,
        thread_id: ThreadId,
        update: Box<
            dyn FnOnce(Option<crate::ThreadMetadata>) -> Option<crate::ThreadMetadata> + Send + 'a,
        >,
        memory_mode: &'a str,
    ) -> anyhow::Result<state_api::ThreadMetadataAtomicWrite> {
        let mut transaction = begin_immediate(&self.pool).await?;
        let existing = get_thread_with_executor(&mut *transaction, thread_id).await?;
        let existed = existing.is_some();
        let Some(metadata) = update(existing) else {
            transaction.commit().await?;
            return Ok(if existed {
                state_api::ThreadMetadataAtomicWrite::Unchanged
            } else {
                state_api::ThreadMetadataAtomicWrite::Missing
            });
        };
        self.upsert_thread_with_executor(&mut *transaction, &metadata, None)
            .await?;
        self.set_thread_memory_mode_with_executor(&mut *transaction, thread_id, memory_mode)
            .await?;
        transaction.commit().await?;
        Ok(state_api::ThreadMetadataAtomicWrite::Written)
    }

    pub async fn get_thread_memory_mode(&self, id: ThreadId) -> anyhow::Result<Option<String>> {
        let row = sqlx::query("SELECT memory_mode FROM threads WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(self.pool.as_ref())
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        match row.try_get::<String, _>("memory_mode") {
            Ok(memory_mode) => Ok(Some(memory_mode)),
            Err(err) => {
                tracing::warn!(thread_id = %id, "failed to read memory_mode column: {err}");
                Err(err.into())
            }
        }
    }

    pub async fn get_thread_subscriptions(
        &self,
        id: ThreadId,
    ) -> anyhow::Result<Option<Vec<PersistedSubscription>>> {
        let row = sqlx::query("SELECT subscriptions FROM threads WHERE id = ?")
            .bind(id.to_string())
            .fetch_optional(self.pool.as_ref())
            .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let subscriptions: Option<String> = row.try_get("subscriptions")?;
        subscriptions
            .map(|subscriptions| serde_json::from_str(&subscriptions).map_err(anyhow::Error::from))
            .transpose()
    }

    pub async fn list_thread_subscription_states(&self) -> anyhow::Result<Vec<(ThreadId, bool)>> {
        let rows = sqlx::query(
            r#"
SELECT id, subscriptions
FROM threads
WHERE archived = 0
  AND subscriptions IS NOT NULL
ORDER BY updated_at_ms DESC
            "#,
        )
        .fetch_all(self.pool.as_ref())
        .await?;
        rows.into_iter()
            .map(|row| {
                let id: String = row.try_get("id")?;
                let subscriptions: String = row.try_get("subscriptions")?;
                let subscriptions: Vec<PersistedSubscription> =
                    serde_json::from_str(&subscriptions)?;
                Ok((ThreadId::try_from(id)?, !subscriptions.is_empty()))
            })
            .collect()
    }

    /// Get dynamic tools for a thread, if present.
    pub async fn get_dynamic_tools(
        &self,
        thread_id: ThreadId,
    ) -> anyhow::Result<Option<Vec<DynamicToolSpec>>> {
        let rows = sqlx::query(
            r#"
SELECT namespace, name, description, input_schema, defer_loading
FROM thread_dynamic_tools
WHERE thread_id = ?
ORDER BY position ASC
            "#,
        )
        .bind(thread_id.to_string())
        .fetch_all(self.pool.as_ref())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut tools = Vec::with_capacity(rows.len());
        for row in rows {
            let input_schema: String = row.try_get("input_schema")?;
            let input_schema = serde_json::from_str::<Value>(input_schema.as_str())?;
            tools.push(DynamicToolSpec {
                namespace: row.try_get("namespace")?,
                name: row.try_get("name")?,
                description: row.try_get("description")?,
                input_schema,
                defer_loading: row.try_get("defer_loading")?,
            });
        }
        Ok(Some(tools))
    }

    /// Get persisted thread-level skills for a thread, if present.
    pub async fn get_thread_skills(
        &self,
        thread_id: ThreadId,
    ) -> anyhow::Result<Option<Vec<ThreadSkill>>> {
        let rows = sqlx::query(
            r#"
SELECT name, path, kind
FROM thread_skills
WHERE thread_id = ?
ORDER BY position ASC
            "#,
        )
        .bind(thread_id.to_string())
        .fetch_all(self.pool.as_ref())
        .await?;
        if rows.is_empty() {
            return Ok(None);
        }
        let mut skills = Vec::with_capacity(rows.len());
        for row in rows {
            let kind: String = row.try_get("kind")?;
            skills.push(ThreadSkill {
                name: row.try_get("name")?,
                path: row.try_get("path")?,
                kind: serde_json::from_value(Value::String(kind))?,
            });
        }
        Ok(Some(skills))
    }

    /// Find a rollout path by thread id using the underlying database.
    pub async fn find_rollout_path_by_id(
        &self,
        id: ThreadId,
        archived_only: Option<bool>,
    ) -> anyhow::Result<Option<PathBuf>> {
        let mut builder =
            QueryBuilder::<Sqlite>::new("SELECT rollout_path FROM threads WHERE id = ");
        builder.push_bind(id.to_string());
        match archived_only {
            Some(true) => {
                builder.push(" AND archived = 1");
            }
            Some(false) => {
                builder.push(" AND archived = 0");
            }
            None => {}
        }
        let row = builder.build().fetch_optional(self.pool.as_ref()).await?;
        let Some(row) = row else {
            return Ok(None);
        };
        match row.try_get::<String, _>("rollout_path") {
            Ok(rollout_path) => Ok(Some(PathBuf::from(rollout_path))),
            Err(err) => {
                tracing::warn!(thread_id = %id, "failed to read rollout_path column: {err}");
                Err(err.into())
            }
        }
    }

    /// Find the newest thread whose user-facing title exactly matches `title`.
    pub async fn find_thread_by_exact_title(
        &self,
        title: &str,
        allowed_sources: &[String],
        model_providers: Option<&[String]>,
        archived_only: bool,
        cwd: Option<&Path>,
    ) -> anyhow::Result<Option<crate::ThreadMetadata>> {
        let mut builder = QueryBuilder::<Sqlite>::new("");
        push_thread_select_columns(&mut builder);
        builder.push(" FROM threads");
        push_thread_filters(
            &mut builder,
            ThreadFilterOptions {
                archived_only,
                allowed_sources,
                model_providers,
                cwd_filters: None,
                anchor: None,
                sort_key: crate::SortKey::UpdatedAt,
                sort_direction: SortDirection::Desc,
                search_term: None,
            },
        );
        builder.push(" AND threads.title = ");
        builder.push_bind(title);
        if let Some(cwd) = cwd {
            builder.push(" AND threads.cwd = ");
            builder.push_bind(cwd.display().to_string());
        }
        push_thread_order_and_limit(
            &mut builder,
            crate::SortKey::UpdatedAt,
            SortDirection::Desc,
            /*limit*/ 1,
        );

        let row = builder.build().fetch_optional(self.pool.as_ref()).await?;
        row.map(|row| ThreadRow::try_from_row(&row).and_then(crate::ThreadMetadata::try_from))
            .transpose()
    }

    /// List threads using the underlying database.
    pub async fn list_threads(
        &self,
        page_size: usize,
        filters: ThreadFilterOptions<'_>,
    ) -> anyhow::Result<crate::ThreadsPage> {
        let limit = page_size.saturating_add(1);
        let sort_key = filters.sort_key;
        let sort_direction = filters.sort_direction;

        let mut builder = QueryBuilder::<Sqlite>::new("");
        push_thread_select_columns(&mut builder);
        builder.push(" FROM threads");
        push_thread_filters(&mut builder, filters);
        push_thread_order_and_limit(&mut builder, sort_key, sort_direction, limit);

        let rows = builder.build().fetch_all(self.pool.as_ref()).await?;
        let mut items = rows
            .into_iter()
            .map(|row| ThreadRow::try_from_row(&row).and_then(ThreadMetadata::try_from))
            .collect::<Result<Vec<_>, _>>()?;
        let num_scanned_rows = items.len();
        let next_anchor = if items.len() > page_size {
            items.pop();
            items.last().map(|item| anchor_from_item(item, sort_key))
        } else {
            None
        };
        Ok(ThreadsPage {
            items,
            next_anchor,
            num_scanned_rows,
        })
    }

    /// List thread ids using the underlying database (no rollout scanning).
    pub async fn list_thread_ids(
        &self,
        limit: usize,
        anchor: Option<&crate::Anchor>,
        sort_key: crate::SortKey,
        allowed_sources: &[String],
        model_providers: Option<&[String]>,
        archived_only: bool,
    ) -> anyhow::Result<Vec<ThreadId>> {
        let mut builder = QueryBuilder::<Sqlite>::new("SELECT threads.id FROM threads");
        push_thread_filters(
            &mut builder,
            ThreadFilterOptions {
                archived_only,
                allowed_sources,
                model_providers,
                cwd_filters: None,
                anchor,
                sort_key,
                sort_direction: SortDirection::Desc,
                search_term: None,
            },
        );
        push_thread_order_and_limit(&mut builder, sort_key, SortDirection::Desc, limit);

        let rows = builder.build().fetch_all(self.pool.as_ref()).await?;
        rows.into_iter()
            .map(|row| {
                let id: String = row.try_get("id")?;
                Ok(ThreadId::try_from(id)?)
            })
            .collect()
    }

    /// Insert or replace thread metadata directly.
    pub async fn upsert_thread(&self, metadata: &crate::ThreadMetadata) -> anyhow::Result<()> {
        self.upsert_thread_with_creation_memory_mode(metadata, /*creation_memory_mode*/ None)
            .await
    }

    pub async fn insert_thread_if_absent(
        &self,
        metadata: &crate::ThreadMetadata,
    ) -> anyhow::Result<bool> {
        let updated_at = self.allocate_thread_updated_at(metadata.updated_at)?;
        let preview = metadata_preview(metadata);
        let result = sqlx::query(
            r#"
INSERT INTO threads (
    id,
    rollout_path,
    created_at,
    updated_at,
    created_at_ms,
    updated_at_ms,
    source,
    thread_source,
    root_thread_mode,
    system_thread,
    agent_nickname,
    agent_role,
    agent_role_description,
    agent_role_instructions,
    applied_base_instructions,
    model_provider,
    model,
    reasoning_effort,
    run_config,
    cwd,
    cli_version,
    title,
    preview,
    sandbox_policy,
    approval_mode,
    tokens_used,
    first_user_message,
    archived,
    archived_at,
    git_sha,
    git_branch,
    git_origin_url,
    memory_mode,
    subscriptions,
    thread_status,
    title_initialized
) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
ON CONFLICT(id) DO NOTHING
            "#,
        )
        .bind(metadata.id.to_string())
        .bind(metadata.rollout_path.display().to_string())
        .bind(datetime_to_epoch_seconds(metadata.created_at))
        .bind(datetime_to_epoch_seconds(updated_at))
        .bind(datetime_to_epoch_millis(metadata.created_at))
        .bind(datetime_to_epoch_millis(updated_at))
        .bind(metadata.source.as_str())
        .bind(
            metadata
                .thread_source
                .map(protocol::protocol::ThreadSource::as_str),
        )
        .bind(metadata.root_thread_mode.map(root_thread_mode_as_str))
        .bind(metadata.system_thread.map(system_thread_as_str))
        .bind(metadata.agent_nickname.as_deref())
        .bind(metadata.agent_role.as_deref())
        .bind(metadata.agent_role_description.as_deref())
        .bind(metadata.agent_role_instructions.as_deref())
        .bind(metadata.applied_base_instructions.as_deref())
        .bind(metadata.model_provider.as_str())
        .bind(metadata.model.as_deref())
        .bind(
            metadata
                .reasoning_effort
                .as_ref()
                .map(crate::extract::enum_to_string),
        )
        .bind(
            metadata
                .run_config
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
        )
        .bind(metadata.cwd.display().to_string())
        .bind(metadata.cli_version.as_str())
        .bind(metadata.title.as_str())
        .bind(preview)
        .bind(metadata.sandbox_policy.as_str())
        .bind(metadata.approval_mode.as_str())
        .bind(metadata.tokens_used)
        .bind(metadata.first_user_message.as_deref().unwrap_or_default())
        .bind(metadata.archived_at.is_some())
        .bind(metadata.archived_at.map(datetime_to_epoch_seconds))
        .bind(metadata.git_sha.as_deref())
        .bind(metadata.git_branch.as_deref())
        .bind(metadata.git_origin_url.as_deref())
        .bind("enabled")
        .bind(serialize_subscriptions(metadata.subscriptions.as_ref())?)
        .bind(serialize_thread_lifecycle_status(
            metadata.thread_status.as_ref(),
        )?)
        .bind(thread_title_is_initialized(metadata))
        .execute(self.pool.as_ref())
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn set_thread_memory_mode(
        &self,
        thread_id: ThreadId,
        memory_mode: &str,
    ) -> anyhow::Result<bool> {
        self.set_thread_memory_mode_with_executor(self.pool.as_ref(), thread_id, memory_mode)
            .await
    }

    async fn set_thread_memory_mode_with_executor<'e, E>(
        &self,
        executor: E,
        thread_id: ThreadId,
        memory_mode: &str,
    ) -> anyhow::Result<bool>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let result = sqlx::query("UPDATE threads SET memory_mode = ? WHERE id = ?")
            .bind(memory_mode)
            .bind(thread_id.to_string())
            .execute(executor)
            .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn update_thread_title(
        &self,
        thread_id: ThreadId,
        title: &str,
    ) -> anyhow::Result<bool> {
        let result =
            sqlx::query("UPDATE threads SET title = ?, title_initialized = 1 WHERE id = ?")
                .bind(title)
                .bind(thread_id.to_string())
                .execute(self.pool.as_ref())
                .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn set_thread_title_if_absent(
        &self,
        thread_id: ThreadId,
        title: &str,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            r#"
UPDATE threads
SET title = ?, title_initialized = 1
WHERE id = ?
  AND title_initialized = 0
            "#,
        )
        .bind(title)
        .bind(thread_id.to_string())
        .execute(self.pool.as_ref())
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn touch_thread_updated_at(
        &self,
        thread_id: ThreadId,
        updated_at: DateTime<Utc>,
    ) -> anyhow::Result<bool> {
        let updated_at = self.allocate_thread_updated_at(updated_at)?;
        let result =
            sqlx::query("UPDATE threads SET updated_at = ?, updated_at_ms = ? WHERE id = ?")
                .bind(datetime_to_epoch_seconds(updated_at))
                .bind(datetime_to_epoch_millis(updated_at))
                .bind(thread_id.to_string())
                .execute(self.pool.as_ref())
                .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Allocate a persisted `updated_at` value for thread-list cursor ordering.
    ///
    /// We keep a process-local high-water mark so hot rollout writes can get unique,
    /// monotonic millisecond timestamps without querying SQLite on every update. Older
    /// backfill/repair timestamps are allowed through unchanged so historical ordering
    /// remains tied to the rollout file mtimes.
    fn allocate_thread_updated_at(
        &self,
        updated_at: DateTime<Utc>,
    ) -> anyhow::Result<DateTime<Utc>> {
        let candidate = datetime_to_epoch_millis(updated_at);
        let allocated = loop {
            let current = self.thread_updated_at_millis.load(Ordering::Relaxed);

            // New wall-clock time: advance the process-local high-water mark and use it as-is.
            if candidate > current {
                if self
                    .thread_updated_at_millis
                    .compare_exchange(current, candidate, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
                {
                    break candidate;
                }
                continue;
            }

            // Older timestamps come from backfill/repair paths that preserve rollout mtimes.
            // Do not drag historical rows forward just because this process has seen newer writes.
            if candidate.saturating_add(1000) <= current {
                break candidate;
            }

            // Same hot one-second bucket as the current high-water mark. Allocate the next
            // millisecond so updated_at remains unique and cursor-orderable inside the process.
            let bumped = current.saturating_add(1);
            if self
                .thread_updated_at_millis
                .compare_exchange(current, bumped, Ordering::Relaxed, Ordering::Relaxed)
                .is_ok()
            {
                break bumped;
            }
        };
        epoch_millis_to_datetime(allocated)
    }

    pub async fn update_thread_git_info(
        &self,
        thread_id: ThreadId,
        git_sha: Option<Option<&str>>,
        git_branch: Option<Option<&str>>,
        git_origin_url: Option<Option<&str>>,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            r#"
UPDATE threads
SET
    git_sha = CASE WHEN ? THEN ? ELSE git_sha END,
    git_branch = CASE WHEN ? THEN ? ELSE git_branch END,
    git_origin_url = CASE WHEN ? THEN ? ELSE git_origin_url END
WHERE id = ?
            "#,
        )
        .bind(git_sha.is_some())
        .bind(git_sha.flatten())
        .bind(git_branch.is_some())
        .bind(git_branch.flatten())
        .bind(git_origin_url.is_some())
        .bind(git_origin_url.flatten())
        .bind(thread_id.to_string())
        .execute(self.pool.as_ref())
        .await?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn set_thread_status(
        &self,
        thread_id: ThreadId,
        status: Option<&ThreadLifecycleStatus>,
    ) -> anyhow::Result<bool> {
        let serialized_status = serialize_thread_lifecycle_status(status)?;
        let result =
            sqlx::query("UPDATE threads SET thread_status = ?, last_run_status = ? WHERE id = ?")
                .bind(&serialized_status)
                .bind(&serialized_status)
                .bind(thread_id.to_string())
                .execute(self.pool.as_ref())
                .await?;
        Ok(result.rows_affected() > 0)
    }

    async fn upsert_thread_with_creation_memory_mode(
        &self,
        metadata: &crate::ThreadMetadata,
        creation_memory_mode: Option<&str>,
    ) -> anyhow::Result<()> {
        self.upsert_thread_with_executor(self.pool.as_ref(), metadata, creation_memory_mode)
            .await
    }

    async fn upsert_thread_with_executor<'e, E>(
        &self,
        executor: E,
        metadata: &crate::ThreadMetadata,
        creation_memory_mode: Option<&str>,
    ) -> anyhow::Result<()>
    where
        E: Executor<'e, Database = Sqlite>,
    {
        let updated_at = self.allocate_thread_updated_at(metadata.updated_at)?;
        let preview = metadata_preview(metadata);
        // Backfill/reconcile callers merge existing git info before upserting, but that
        // read/modify/write is not atomic. Preserve non-null SQLite git fields here so
        // an explicit metadata update cannot be lost if a stale rollout upsert lands later.
        // Lifecycle is independently owned by set_thread_status. A rollout metadata
        // snapshot may predate a final status (or a new turn); only initialize it on INSERT.
        sqlx::query(
            r#"
INSERT INTO threads (
    id,
    rollout_path,
    created_at,
    updated_at,
    created_at_ms,
    updated_at_ms,
    source,
    thread_source,
    root_thread_mode,
    system_thread,
    agent_nickname,
    agent_role,
    agent_role_description,
    agent_role_instructions,
    applied_base_instructions,
    model_provider,
    model,
    reasoning_effort,
    run_config,
    cwd,
    cli_version,
    title,
    preview,
    sandbox_policy,
    approval_mode,
    tokens_used,
    first_user_message,
    archived,
    archived_at,
    git_sha,
    git_branch,
    git_origin_url,
    memory_mode,
    subscriptions,
    thread_status,
    title_initialized
) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
ON CONFLICT(id) DO UPDATE SET
    rollout_path = excluded.rollout_path,
    created_at = excluded.created_at,
    updated_at = excluded.updated_at,
    created_at_ms = excluded.created_at_ms,
    updated_at_ms = excluded.updated_at_ms,
    source = excluded.source,
    thread_source = excluded.thread_source,
    root_thread_mode = COALESCE(excluded.root_thread_mode, threads.root_thread_mode),
    system_thread = COALESCE(excluded.system_thread, threads.system_thread),
    agent_nickname = excluded.agent_nickname,
    agent_role = excluded.agent_role,
    agent_role_description = excluded.agent_role_description,
    agent_role_instructions = excluded.agent_role_instructions,
    applied_base_instructions = excluded.applied_base_instructions,
    model_provider = excluded.model_provider,
    model = excluded.model,
    reasoning_effort = excluded.reasoning_effort,
    run_config = COALESCE(excluded.run_config, threads.run_config),
    cwd = excluded.cwd,
    cli_version = excluded.cli_version,
    title = CASE
        WHEN threads.title_initialized = 1 THEN threads.title
        ELSE excluded.title
    END,
    preview = COALESCE(NULLIF(excluded.preview, ''), threads.preview),
    sandbox_policy = excluded.sandbox_policy,
    approval_mode = excluded.approval_mode,
    tokens_used = excluded.tokens_used,
    first_user_message = excluded.first_user_message,
    archived = excluded.archived,
    archived_at = excluded.archived_at,
    git_sha = COALESCE(threads.git_sha, excluded.git_sha),
    git_branch = COALESCE(threads.git_branch, excluded.git_branch),
    git_origin_url = COALESCE(threads.git_origin_url, excluded.git_origin_url),
    subscriptions = COALESCE(excluded.subscriptions, threads.subscriptions),
    title_initialized = MAX(threads.title_initialized, excluded.title_initialized)
            "#,
        )
        .bind(metadata.id.to_string())
        .bind(metadata.rollout_path.display().to_string())
        .bind(datetime_to_epoch_seconds(metadata.created_at))
        .bind(datetime_to_epoch_seconds(updated_at))
        .bind(datetime_to_epoch_millis(metadata.created_at))
        .bind(datetime_to_epoch_millis(updated_at))
        .bind(metadata.source.as_str())
        .bind(
            metadata
                .thread_source
                .map(protocol::protocol::ThreadSource::as_str),
        )
        .bind(metadata.root_thread_mode.map(root_thread_mode_as_str))
        .bind(metadata.system_thread.map(system_thread_as_str))
        .bind(metadata.agent_nickname.as_deref())
        .bind(metadata.agent_role.as_deref())
        .bind(metadata.agent_role_description.as_deref())
        .bind(metadata.agent_role_instructions.as_deref())
        .bind(metadata.applied_base_instructions.as_deref())
        .bind(metadata.model_provider.as_str())
        .bind(metadata.model.as_deref())
        .bind(
            metadata
                .reasoning_effort
                .as_ref()
                .map(crate::extract::enum_to_string),
        )
        .bind(
            metadata
                .run_config
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
        )
        .bind(metadata.cwd.display().to_string())
        .bind(metadata.cli_version.as_str())
        .bind(metadata.title.as_str())
        .bind(preview)
        .bind(metadata.sandbox_policy.as_str())
        .bind(metadata.approval_mode.as_str())
        .bind(metadata.tokens_used)
        .bind(metadata.first_user_message.as_deref().unwrap_or_default())
        .bind(metadata.archived_at.is_some())
        .bind(metadata.archived_at.map(datetime_to_epoch_seconds))
        .bind(metadata.git_sha.as_deref())
        .bind(metadata.git_branch.as_deref())
        .bind(metadata.git_origin_url.as_deref())
        .bind(creation_memory_mode.unwrap_or("enabled"))
        .bind(serialize_subscriptions(metadata.subscriptions.as_ref())?)
        .bind(serialize_thread_lifecycle_status(
            metadata.thread_status.as_ref(),
        )?)
        .bind(thread_title_is_initialized(metadata))
        .execute(executor)
        .await?;
        Ok(())
    }

    /// Persist dynamic tools for a thread if none have been stored yet.
    ///
    /// Dynamic tools are defined at thread start and should not change afterward.
    /// This only writes the first time we see tools for a given thread.
    pub async fn persist_dynamic_tools(
        &self,
        thread_id: ThreadId,
        tools: Option<&[DynamicToolSpec]>,
    ) -> anyhow::Result<()> {
        let Some(serialized_tools) = serialize_dynamic_tools(tools)? else {
            return Ok(());
        };
        let mut tx = begin_deferred(&self.pool).await?;
        insert_dynamic_tools(&mut *tx, thread_id, &serialized_tools).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Persist or replace aggregate thread-level skills for a thread.
    pub async fn persist_thread_skills(
        &self,
        thread_id: ThreadId,
        skills: Option<&[ThreadSkill]>,
    ) -> anyhow::Result<()> {
        let serialized_skills = serialize_thread_skills(skills)?;
        let mut tx = begin_deferred(&self.pool).await?;
        replace_thread_skills(&mut *tx, thread_id, &serialized_skills).await?;
        tx.commit().await?;
        Ok(())
    }

    /// Apply rollout items incrementally using the underlying database.
    pub async fn apply_rollout_items(
        &self,
        builder: &ThreadMetadataBuilder,
        items: &[RolloutItem],
        new_thread_memory_mode: Option<&str>,
        updated_at_override: Option<DateTime<Utc>>,
    ) -> anyhow::Result<()> {
        if items.is_empty() {
            return Ok(());
        }
        let updated_at = match updated_at_override {
            Some(updated_at) => Some(updated_at),
            None => file_modified_time_utc(builder.rollout_path.as_path()).await,
        };
        let dynamic_tools = extract_dynamic_tools(items);
        let thread_skills = extract_thread_skills(items);
        // The metadata read-modify-write and the follow-up rows run in one IMMEDIATE
        // transaction: a concurrent writer (metadata update, reconcile, another rollout
        // flush) can neither interleave a stale snapshot nor make the first write
        // upgrade a read snapshot and fail with SQLITE_BUSY.
        let mut transaction = begin_immediate(&self.pool).await?;
        let existing_metadata = get_thread_with_executor(&mut *transaction, builder.id).await?;
        let mut metadata = existing_metadata
            .clone()
            .unwrap_or_else(|| builder.build(&self.default_provider));
        metadata.rollout_path = builder.rollout_path.clone();
        for item in items {
            apply_rollout_item(&mut metadata, item, &self.default_provider);
        }
        if let Some(subscriptions) = extract_thread_subscriptions(items) {
            metadata.subscriptions = Some(subscriptions);
        }
        if let Some(existing_metadata) = existing_metadata.as_ref() {
            metadata.prefer_existing_git_info(existing_metadata);
            metadata.prefer_existing_subscriptions(existing_metadata);
            metadata.prefer_existing_reconciled_run_config(existing_metadata);
        }
        if let Some(updated_at) = updated_at {
            metadata.updated_at = updated_at;
        }
        // Keep the thread upsert before dynamic tools to satisfy the foreign key constraint:
        // thread_dynamic_tools.thread_id -> threads.id.
        let creation_memory_mode = if existing_metadata.is_none() {
            new_thread_memory_mode
        } else {
            None
        };
        self.upsert_thread_with_executor(&mut *transaction, &metadata, creation_memory_mode)
            .await?;
        if let Some(memory_mode) = extract_memory_mode(items) {
            self.set_thread_memory_mode_with_executor(
                &mut *transaction,
                builder.id,
                memory_mode.as_str(),
            )
            .await?;
        }
        if let Some(dynamic_tools) = dynamic_tools
            && let Some(serialized_tools) = serialize_dynamic_tools(dynamic_tools.as_deref())?
        {
            insert_dynamic_tools(&mut *transaction, builder.id, &serialized_tools).await?;
        }
        if let Some(thread_skills) = thread_skills {
            let serialized_skills = serialize_thread_skills(thread_skills.as_deref())?;
            replace_thread_skills(&mut *transaction, builder.id, &serialized_skills).await?;
        }
        transaction.commit().await?;
        Ok(())
    }

    /// Mark a thread as archived using the underlying database.
    pub async fn mark_archived(
        &self,
        thread_id: ThreadId,
        rollout_path: &Path,
        archived_at: DateTime<Utc>,
    ) -> anyhow::Result<()> {
        let updated_at = file_modified_time_utc(rollout_path).await;
        let rollout_path = rollout_path.to_path_buf();
        self.update_thread_metadata_atomic_if(
            thread_id,
            Box::new(move |existing| {
                let mut metadata = existing?;
                metadata.archived_at = Some(archived_at);
                metadata.rollout_path = rollout_path;
                if let Some(updated_at) = updated_at {
                    metadata.updated_at = updated_at;
                }
                Some(metadata)
            }),
        )
        .await
        .map(|_| ())
    }

    /// Settle a just-archived thread's persisted lifecycle to a terminal status.
    ///
    /// Archive closes the current work, so a row that is still `active`/`waiting`
    /// (or has no lifecycle fact at all) must not keep reporting running work
    /// after its rollout has left the live tree. Unfinished work settles as
    /// `interrupted` (the archive teardown stopped the thread); a row with no
    /// lifecycle fact settles as `completed` with no message. An already-terminal
    /// status is left untouched, so a completed thread keeps its
    /// `last_agent_message`.
    ///
    /// The update is a compare-and-set on the value read, so a concurrent newer
    /// terminal write is never clobbered and repeated calls are no-ops.
    /// `thread_status` and `last_run_status` stay in sync, matching
    /// [`Self::set_thread_status`].
    pub async fn settle_archived_thread_lifecycle(
        &self,
        thread_id: ThreadId,
    ) -> anyhow::Result<bool> {
        let Some(metadata) = self.get_thread(thread_id).await? else {
            return Ok(false);
        };
        let Some(settled) = settled_archived_lifecycle(metadata.thread_status.as_ref()) else {
            return Ok(false);
        };
        let previous = serialize_thread_lifecycle_status(metadata.thread_status.as_ref())?;
        let settled = serialize_thread_lifecycle_status(Some(&settled))?;
        // Compare-and-set on the value we read: a concurrent newer terminal write
        // wins instead of being clobbered by this settle.
        let result = sqlx::query(
            r#"
UPDATE threads
SET thread_status = ?, last_run_status = ?
WHERE id = ? AND thread_status IS ?
            "#,
        )
        .bind(settled.as_deref())
        .bind(settled.as_deref())
        .bind(thread_id.to_string())
        .bind(previous.as_deref())
        .execute(self.pool.as_ref())
        .await?;
        Ok(result.rows_affected() > 0)
    }

    /// Settle archived threads whose persisted lifecycle is still `active` but
    /// whose rollout file no longer exists.
    ///
    /// Older archive paths moved the rollout and marked the row archived without
    /// writing a terminal lifecycle, so a running thread could stay `active`
    /// forever. Once the rollout is gone there is no live turn behind that
    /// status, so it is a stale fact rather than authority; settle it as
    /// `interrupted`, matching the archive teardown that stopped the thread.
    ///
    /// Only rows that are both archived and missing their rollout are touched,
    /// so an archived thread whose file is still present (a real in-flight
    /// archive) keeps its status, and active threads are never affected.
    /// Idempotent: re-running finds nothing to repair.
    pub async fn repair_archived_active_threads_without_rollout(&self) -> anyhow::Result<usize> {
        // `thread_status` is compact `serde_json` output, so the tag has no
        // interior whitespace. Only unfinished rows can be stale.
        let rows = sqlx::query_as::<_, (String, String)>(
            r#"
SELECT id, rollout_path FROM threads
WHERE archived = 1
  AND (thread_status LIKE '%"type":"active"%' OR thread_status LIKE '%"type":"waiting"%')
            "#,
        )
        .fetch_all(self.pool.as_ref())
        .await?;

        let mut repaired = 0;
        for (id, rollout_path) in rows {
            let Ok(thread_id) = ThreadId::from_string(&id) else {
                continue;
            };
            // `unwrap_or(true)` treats an unreadable path as present: only a
            // definite "file is gone" justifies rewriting the row.
            if tokio::fs::try_exists(rollout_path).await.unwrap_or(true) {
                continue;
            }
            if self.settle_archived_thread_lifecycle(thread_id).await? {
                repaired += 1;
            }
        }
        if repaired > 0 {
            tracing::warn!(
                "settled {repaired} archived thread(s) still active with a missing rollout"
            );
        }
        Ok(repaired)
    }

    /// Mark a thread as unarchived using the underlying database.
    pub async fn mark_unarchived(
        &self,
        thread_id: ThreadId,
        rollout_path: &Path,
    ) -> anyhow::Result<()> {
        let updated_at = file_modified_time_utc(rollout_path).await;
        let rollout_path = rollout_path.to_path_buf();
        self.update_thread_metadata_atomic_if(
            thread_id,
            Box::new(move |existing| {
                let mut metadata = existing?;
                metadata.archived_at = None;
                metadata.rollout_path = rollout_path;
                if let Some(updated_at) = updated_at {
                    metadata.updated_at = updated_at;
                }
                Some(metadata)
            }),
        )
        .await
        .map(|_| ())
    }

    /// Delete a thread metadata row by id.
    pub async fn delete_thread(&self, thread_id: ThreadId) -> anyhow::Result<u64> {
        let result = sqlx::query("DELETE FROM threads WHERE id = ?")
            .bind(thread_id.to_string())
            .execute(self.pool.as_ref())
            .await?;
        Ok(result.rows_affected())
    }

    /// Atomically delete persisted thread metadata and spawn edges, then commit deleted tombstones.
    pub async fn delete_thread_subtree(&self, thread_ids: &[ThreadId]) -> anyhow::Result<u64> {
        let mut transaction = begin_immediate(&self.pool).await?;
        let mut deleted_threads = 0;
        for chunk in thread_ids.chunks(THREAD_SUBTREE_DELETE_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new("DELETE FROM threads WHERE id IN (");
            {
                let mut separated = builder.separated(", ");
                for thread_id in chunk {
                    separated.push_bind(thread_id.to_string());
                }
            }
            builder.push(")");
            deleted_threads += builder
                .build()
                .execute(&mut *transaction)
                .await?
                .rows_affected();
        }
        let thread_ids = thread_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let updated_at_ms = Utc::now().timestamp_millis();
        for chunk in thread_ids.chunks(DELETED_TOMBSTONES_UPSERT_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new(
                r#"
INSERT INTO agent_deletion_states (thread_id, state, updated_at_ms)
                "#,
            );
            builder.push_values(chunk, |mut row, thread_id| {
                row.push_bind(thread_id.as_str())
                    .push_bind(AgentDeletionState::Deleted.as_ref())
                    .push_bind(updated_at_ms);
            });
            builder.push(
                r#"
ON CONFLICT(thread_id) DO UPDATE SET
    state = excluded.state,
    updated_at_ms = excluded.updated_at_ms
                "#,
            );
            builder.build().execute(&mut *transaction).await?;
        }
        transaction.commit().await?;
        Ok(deleted_threads)
    }

}

pub(super) fn push_thread_select_columns(builder: &mut QueryBuilder<'_, Sqlite>) {
    builder.push(
        r#"
SELECT
    threads.id,
    threads.rollout_path,
    threads.created_at_ms AS created_at,
    threads.updated_at_ms AS updated_at,
    threads.source,
    threads.thread_source,
    threads.root_thread_mode,
    threads.system_thread,
    threads.agent_nickname,
    threads.agent_role,
    threads.agent_role_description,
    threads.agent_role_instructions,
    threads.applied_base_instructions,
    threads.model_provider,
    threads.model,
    threads.reasoning_effort,
    threads.run_config,
    threads.cwd,
    threads.cli_version,
    threads.title,
    threads.title_initialized,
    threads.preview,
    threads.sandbox_policy,
    threads.approval_mode,
    threads.tokens_used,
    threads.first_user_message,
    threads.archived_at,
    threads.git_sha,
    threads.git_branch,
    threads.git_origin_url,
    threads.subscriptions,
    threads.thread_status
"#,
    );
}

fn serialize_dynamic_tools(
    tools: Option<&[DynamicToolSpec]>,
) -> anyhow::Result<Option<Vec<(i64, &DynamicToolSpec, String)>>> {
    let Some(tools) = tools else {
        return Ok(None);
    };
    if tools.is_empty() {
        return Ok(None);
    }
    let serialized = tools
        .iter()
        .enumerate()
        .map(|(idx, tool)| {
            Ok((
                i64::try_from(idx).unwrap_or(i64::MAX),
                tool,
                serde_json::to_string(&tool.input_schema)?,
            ))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(Some(serialized))
}

async fn insert_dynamic_tools(
    conn: &mut SqliteConnection,
    thread_id: ThreadId,
    serialized_tools: &[(i64, &DynamicToolSpec, String)],
) -> anyhow::Result<()> {
    let thread_id = thread_id.to_string();
    for chunk in serialized_tools.chunks(DYNAMIC_TOOLS_INSERT_CHUNK_SIZE) {
        let mut builder = QueryBuilder::<Sqlite>::new(
            r#"
INSERT INTO thread_dynamic_tools (
    thread_id,
    position,
    namespace,
    name,
    description,
    input_schema,
    defer_loading
) "#,
        );
        builder.push_values(chunk, |mut row, (position, tool, input_schema)| {
            row.push_bind(thread_id.as_str())
                .push_bind(*position)
                .push_bind(tool.namespace.as_deref())
                .push_bind(tool.name.as_str())
                .push_bind(tool.description.as_str())
                .push_bind(input_schema.as_str())
                .push_bind(tool.defer_loading);
        });
        builder.push(" ON CONFLICT(thread_id, position) DO NOTHING");
        builder.build().execute(&mut *conn).await?;
    }
    Ok(())
}

fn serialize_thread_skills(
    skills: Option<&[ThreadSkill]>,
) -> anyhow::Result<Vec<(i64, &ThreadSkill, String)>> {
    skills
        .unwrap_or_default()
        .iter()
        .enumerate()
        .map(|(idx, skill)| {
            Ok((
                i64::try_from(idx).unwrap_or(i64::MAX),
                skill,
                serde_json::to_value(skill.kind)?
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            ))
        })
        .collect()
}

async fn replace_thread_skills(
    conn: &mut SqliteConnection,
    thread_id: ThreadId,
    serialized_skills: &[(i64, &ThreadSkill, String)],
) -> anyhow::Result<()> {
    let thread_id = thread_id.to_string();
    sqlx::query("DELETE FROM thread_skills WHERE thread_id = ?")
        .bind(thread_id.as_str())
        .execute(&mut *conn)
        .await?;
    for chunk in serialized_skills.chunks(THREAD_SKILLS_INSERT_CHUNK_SIZE) {
        let mut builder = QueryBuilder::<Sqlite>::new(
            r#"
INSERT INTO thread_skills (
    thread_id,
    position,
    name,
    path,
    kind
) "#,
        );
        builder.push_values(chunk, |mut row, (position, skill, kind)| {
            row.push_bind(thread_id.as_str())
                .push_bind(*position)
                .push_bind(skill.name.as_str())
                .push_bind(skill.path.as_str())
                .push_bind(kind.as_str());
        });
        builder.build().execute(&mut *conn).await?;
    }
    Ok(())
}

fn extract_dynamic_tools(items: &[RolloutItem]) -> Option<Option<Vec<DynamicToolSpec>>> {
    items.iter().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => Some(meta_line.meta.dynamic_tools.clone()),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    })
}

fn extract_thread_skills(items: &[RolloutItem]) -> Option<Option<Vec<ThreadSkill>>> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(event)) => {
            Some(Some(event.skills.clone()))
        }
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::SessionMeta(_)
        | RolloutItem::EventMsg(_) => None,
    })
}

fn extract_memory_mode(items: &[RolloutItem]) -> Option<String> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => meta_line.meta.memory_mode.clone(),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    })
}

fn extract_thread_subscriptions(
    items: &[RolloutItem],
) -> Option<Vec<PersistedSubscription>> {
    items.iter().rev().find_map(|item| match item {
        RolloutItem::SessionMeta(meta_line) => meta_line.meta.subscriptions.clone(),
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::EventMsg(_) => None,
    })
}

fn serialize_subscriptions(
    subscriptions: Option<&Vec<PersistedSubscription>>,
) -> anyhow::Result<Option<String>> {
    subscriptions
        .map(serde_json::to_string)
        .transpose()
        .map_err(anyhow::Error::from)
}

fn serialize_thread_lifecycle_status(
    status: Option<&ThreadLifecycleStatus>,
) -> anyhow::Result<Option<String>> {
    status
        .filter(|status| {
            !matches!(
                status,
                ThreadLifecycleStatus::NotLoaded | ThreadLifecycleStatus::Initializing
            )
        })
        .map(serde_json::to_string)
        .transpose()
        .map_err(anyhow::Error::from)
}

/// Terminal status an archived thread should carry, or `None` when its current
/// status is already terminal (or already settled).
fn settled_archived_lifecycle(
    status: Option<&ThreadLifecycleStatus>,
) -> Option<ThreadLifecycleStatus> {
    match status {
        Some(ThreadLifecycleStatus::Active { .. } | ThreadLifecycleStatus::Waiting { .. }) => {
            Some(ThreadLifecycleStatus::Final {
                result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
            })
        }
        None | Some(ThreadLifecycleStatus::NotLoaded | ThreadLifecycleStatus::Initializing) => {
            Some(ThreadLifecycleStatus::completed(/*last_agent_message*/ None))
        }
        Some(
            ThreadLifecycleStatus::Final { .. } | ThreadLifecycleStatus::SystemError { .. },
        ) => None,
    }
}

#[derive(Clone, Copy)]
pub struct ThreadFilterOptions<'a> {
    pub archived_only: bool,
    pub allowed_sources: &'a [String],
    pub model_providers: Option<&'a [String]>,
    pub cwd_filters: Option<&'a [PathBuf]>,
    pub anchor: Option<&'a crate::Anchor>,
    pub sort_key: SortKey,
    pub sort_direction: SortDirection,
    pub search_term: Option<&'a str>,
}

pub(super) fn push_thread_filters<'a>(
    builder: &mut QueryBuilder<'a, Sqlite>,
    options: ThreadFilterOptions<'a>,
) {
    let ThreadFilterOptions {
        archived_only,
        allowed_sources,
        model_providers,
        cwd_filters,
        anchor,
        sort_key,
        sort_direction,
        search_term,
    } = options;
    builder.push(" WHERE 1 = 1");
    if archived_only {
        builder.push(" AND threads.archived = 1");
    } else {
        builder.push(" AND threads.archived = 0");
    }
    if !allowed_sources.is_empty() {
        builder.push(" AND threads.source IN (");
        let mut separated = builder.separated(", ");
        for source in allowed_sources {
            separated.push_bind(source);
        }
        separated.push_unseparated(")");
    }
    if let Some(model_providers) = model_providers
        && !model_providers.is_empty()
    {
        builder.push(" AND threads.model_provider IN (");
        let mut separated = builder.separated(", ");
        for provider in model_providers {
            separated.push_bind(provider);
        }
        separated.push_unseparated(")");
    }
    match cwd_filters {
        Some([]) => {
            builder.push(" AND 1 = 0");
        }
        Some(cwd_filters) => {
            builder.push(" AND threads.cwd IN (");
            let mut separated = builder.separated(", ");
            for cwd in cwd_filters {
                separated.push_bind(cwd.display().to_string());
            }
            separated.push_unseparated(")");
        }
        None => {}
    }
    if let Some(search_term) = search_term {
        builder.push(" AND (instr(threads.title, ");
        builder.push_bind(search_term);
        builder.push(") > 0 OR instr(threads.preview, ");
        builder.push_bind(search_term);
        builder.push(") > 0)");
    }
    if let Some(anchor) = anchor {
        let anchor_ts = datetime_to_epoch_millis(anchor.ts);
        let column = thread_sort_column(sort_key);
        let operator = match sort_direction {
            SortDirection::Asc => ">",
            SortDirection::Desc => "<",
        };
        builder.push(" AND (");
        builder.push(column);
        builder.push(" ");
        builder.push(operator);
        builder.push(" ");
        builder.push_bind(anchor_ts);
        if let Some(anchor_id) = anchor.id {
            builder.push(" OR (");
            builder.push(column);
            builder.push(" = ");
            builder.push_bind(anchor_ts);
            builder.push(" AND threads.id ");
            builder.push(operator);
            builder.push(" ");
            builder.push_bind(anchor_id.to_string());
            builder.push(")");
        }
        builder.push(")");
    }
}

pub(super) fn push_thread_order_and_limit(
    builder: &mut QueryBuilder<'_, Sqlite>,
    sort_key: SortKey,
    sort_direction: SortDirection,
    limit: usize,
) {
    let order_column = thread_sort_column(sort_key);
    let order_direction = match sort_direction {
        SortDirection::Asc => "ASC",
        SortDirection::Desc => "DESC",
    };
    builder.push(" ORDER BY ");
    builder.push(order_column);
    builder.push(" ");
    builder.push(order_direction);
    builder.push(", threads.id ");
    builder.push(order_direction);
    builder.push(" LIMIT ");
    builder.push_bind(limit as i64);
}

fn anchor_from_item(item: &crate::ThreadMetadata, sort_key: SortKey) -> Anchor {
    let ts = match sort_key {
        // Rollout names no longer carry a timestamp: listings order both sort
        // keys by the rollout head mtime, so `CreatedAt` shares the update clock.
        SortKey::CreatedAt => item.updated_at,
        SortKey::UpdatedAt => item.updated_at,
    };
    Anchor {
        ts,
        id: Some(item.id),
    }
}

fn thread_sort_column(sort_key: SortKey) -> &'static str {
    match sort_key {
        // See `anchor_from_item`: both keys order by the rollout head mtime.
        SortKey::CreatedAt | SortKey::UpdatedAt => "threads.updated_at_ms",
    }
}

fn metadata_preview(metadata: &crate::ThreadMetadata) -> &str {
    metadata
        .preview
        .as_deref()
        .or(metadata.first_user_message.as_deref())
        .unwrap_or_default()
}

fn thread_title_is_initialized(metadata: &crate::ThreadMetadata) -> bool {
    let title = metadata.title.trim();
    !title.is_empty() && metadata.first_user_message.as_deref().map(str::trim) != Some(title)
}

fn system_thread_as_str(mode: protocol::protocol::SystemThreadKind) -> &'static str {
    match mode {
        protocol::protocol::SystemThreadKind::SelfProject => "selfProject",
    }
}

fn root_thread_mode_as_str(mode: protocol::protocol::RootThreadMode) -> &'static str {
    match mode {
        protocol::protocol::RootThreadMode::Chat => "chat",
        protocol::protocol::RootThreadMode::Project => "project",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Anchor;
    use crate::runtime::test_support::test_thread_metadata;
    use crate::runtime::test_support::unique_temp_dir;
    use chrono::Utc;
    use pretty_assertions::assert_eq;
    use protocol::protocol::EventMsg;
    use protocol::protocol::GitInfo;
    use protocol::protocol::SessionMeta;
    use protocol::protocol::SessionMetaLine;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadRunConfig;
    use protocol::protocol::ThreadSkillKind;
    use protocol::subscriptions::PersistedSubscription;
    use serde_json::json;
    use std::path::PathBuf;

    fn dynamic_tool(position: usize, namespace: Option<String>) -> DynamicToolSpec {
        DynamicToolSpec {
            namespace,
            name: format!("tool-{position}"),
            description: format!("description-{position}"),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "position": {
                        "type": "integer",
                        "const": position,
                    },
                },
            }),
            defer_loading: position % 2 == 0,
        }
    }

    fn thread_skill(position: usize) -> ThreadSkill {
        ThreadSkill {
            name: format!("skill-{position}"),
            path: format!("/skills/{position}/SKILL.md"),
            kind: match position % 3 {
                0 => ThreadSkillKind::Explicit,
                1 => ThreadSkillKind::Implicit,
                _ => ThreadSkillKind::All,
            },
        }
    }

    #[test]
    fn serialize_subscriptions_accepts_legacy_schedule_entries() {
        // A legacy schedule entry must serialize so metadata write-back
        // (upsert/reconcile/backfill) does not fail for old threads.
        let subscriptions = vec![
            PersistedSubscription::Schedule {
                subscription_id: "legacy-schedule".to_string(),
                schedule: Some(json!({ "kind": "every_interval", "interval_ms": 60_000 })),
                label: Some("standup".to_string()),
                message: Some("Run standup checks".to_string()),
            },
            PersistedSubscription::EventCommand {
                subscription_id: "live".to_string(),
                command: "tail -f live.log".to_string(),
                cwd: None,
                label: None,
            },
        ];
        let serialized = serialize_subscriptions(Some(&subscriptions))
            .expect("subscriptions with a legacy schedule must serialize");
        let round_tripped: Vec<PersistedSubscription> =
            serde_json::from_str(serialized.as_deref().expect("serialized subscriptions"))
                .expect("serialized subscriptions must parse back");
        assert_eq!(round_tripped, subscriptions);
    }

    #[tokio::test]
    async fn get_threads_returns_existing_rows_and_omits_missing_ids() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let present_id = ThreadId::new();
        let missing_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, present_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");

        assert!(
            runtime
                .get_threads(&[])
                .await
                .expect("empty batch should succeed")
                .is_empty()
        );
        let rows = runtime
            .get_threads(&[present_id, missing_id])
            .await
            .expect("batch lookup should succeed");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, present_id);
        assert_eq!(rows[0].title, metadata.title);
    }

    #[tokio::test]
    async fn persist_thread_skills_replaces_and_clears_the_ordered_collection() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");
        let initial = vec![thread_skill(0)];
        runtime
            .persist_thread_skills(thread_id, Some(&initial))
            .await
            .expect("initial thread skill should persist");

        runtime
            .persist_thread_skills(thread_id, None)
            .await
            .expect("missing thread skills should clear the collection");
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("thread skills should load"),
            None
        );

        runtime
            .persist_thread_skills(thread_id, Some(&initial))
            .await
            .expect("initial thread skill should persist again");
        runtime
            .persist_thread_skills(thread_id, Some(&[]))
            .await
            .expect("empty thread skills should clear the collection");
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("thread skills should load"),
            None
        );

        let duplicate = thread_skill(1);
        let replacement = vec![duplicate.clone(), duplicate, thread_skill(2)];
        runtime
            .persist_thread_skills(thread_id, Some(&replacement))
            .await
            .expect("duplicate thread skill contents should persist at distinct positions");
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("thread skills should load"),
            Some(replacement)
        );
    }

    #[tokio::test]
    async fn persist_thread_skills_rolls_back_delete_and_prior_chunks_on_later_failure() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");
        let original = vec![thread_skill(999)];
        runtime
            .persist_thread_skills(thread_id, Some(&original))
            .await
            .expect("original thread skill should persist");
        sqlx::query(
            r#"
CREATE TRIGGER fail_thread_skill_insert
BEFORE INSERT ON thread_skills
WHEN NEW.name = 'fail-second-chunk'
BEGIN
    SELECT RAISE(ABORT, 'forced thread skill insert failure');
END
            "#,
        )
        .execute(runtime.pool.as_ref())
        .await
        .expect("failure trigger should install");
        let mut replacement = (0..=THREAD_SKILLS_INSERT_CHUNK_SIZE)
            .map(thread_skill)
            .collect::<Vec<_>>();
        replacement[THREAD_SKILLS_INSERT_CHUNK_SIZE].name = "fail-second-chunk".to_string();

        runtime
            .persist_thread_skills(thread_id, Some(&replacement))
            .await
            .expect_err("second chunk should fail");

        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("original thread skills should load"),
            Some(original)
        );

        sqlx::query("DROP TRIGGER fail_thread_skill_insert")
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should be removed");
        runtime
            .persist_thread_skills(thread_id, Some(&replacement))
            .await
            .expect("all thread skill chunks should persist");
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("replacement thread skills should load"),
            Some(replacement)
        );
    }

    #[tokio::test]
    async fn set_agent_subtree_deletion_state_updates_empty_single_multi_and_duplicate_inputs() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        runtime
            .set_agent_subtree_deletion_state(&[], AgentDeletionState::Deleting)
            .await
            .expect("empty deletion state update should succeed");

        let thread_ids = [ThreadId::new(), ThreadId::new(), ThreadId::new()];
        runtime
            .set_agent_subtree_deletion_state(&thread_ids[..1], AgentDeletionState::Deleting)
            .await
            .expect("single deletion state should persist");
        runtime
            .set_agent_subtree_deletion_state(
                &[thread_ids[0], thread_ids[1], thread_ids[1], thread_ids[2]],
                AgentDeletionState::Blocked,
            )
            .await
            .expect("duplicate deletion state inputs should update");

        for thread_id in thread_ids {
            assert_eq!(
                runtime
                    .get_agent_deletion_state(thread_id)
                    .await
                    .expect("deletion state should load"),
                Some(AgentDeletionState::Blocked)
            );
        }
        let distinct_timestamps = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(DISTINCT updated_at_ms) FROM agent_deletion_states",
        )
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("deletion state timestamps should load");
        assert_eq!(distinct_timestamps, 1);

        runtime
            .set_agent_subtree_deletion_state(&thread_ids[..1], AgentDeletionState::Deleted)
            .await
            .expect("existing deletion state should update");
        assert_eq!(
            runtime
                .get_agent_deletion_state(thread_ids[0])
                .await
                .expect("updated deletion state should load"),
            Some(AgentDeletionState::Deleted)
        );
    }

    #[tokio::test]
    async fn set_agent_subtree_deletion_state_rolls_back_prior_chunks_on_later_failure() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_ids = (0..=AGENT_DELETION_STATES_UPSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        runtime
            .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Deleting)
            .await
            .expect("initial deletion states should persist");
        let failing_thread_id = thread_ids[AGENT_DELETION_STATES_UPSERT_CHUNK_SIZE];
        let trigger = format!(
            r#"
CREATE TRIGGER fail_agent_deletion_state_update
BEFORE UPDATE ON agent_deletion_states
WHEN NEW.thread_id = '{failing_thread_id}' AND NEW.state = 'blocked'
BEGIN
    SELECT RAISE(ABORT, 'forced agent deletion state update failure');
END
            "#,
        );
        sqlx::query(trigger.as_str())
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should install");

        runtime
            .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Blocked)
            .await
            .expect_err("second chunk should fail");

        let deleting_count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM agent_deletion_states WHERE state = 'deleting'",
        )
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("deleting states should count");
        assert_eq!(deleting_count, thread_ids.len() as i64);

        sqlx::query("DROP TRIGGER fail_agent_deletion_state_update")
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should be removed");
        runtime
            .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Blocked)
            .await
            .expect("all deletion state chunks should update");
        let (blocked_count, distinct_timestamps) = sqlx::query_as::<_, (i64, i64)>(
            r#"
SELECT COUNT(*), COUNT(DISTINCT updated_at_ms)
FROM agent_deletion_states
WHERE state = 'blocked'
            "#,
        )
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("blocked states should summarize");
        assert_eq!(blocked_count, thread_ids.len() as i64);
        assert_eq!(distinct_timestamps, 1);
    }

    #[tokio::test]
    async fn begin_agent_subtree_deletion_preserves_admission_results_and_timestamp() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        assert!(
            runtime
                .begin_agent_subtree_deletion(&[])
                .await
                .expect_err("empty deletion admission should fail")
                .to_string()
                .contains("must not be empty")
        );

        let single_id = ThreadId::new();
        assert_eq!(
            runtime
                .begin_agent_subtree_deletion(&[single_id])
                .await
                .expect("single deletion admission should succeed"),
            AgentDeletionAdmission::Started
        );
        runtime
            .set_agent_subtree_deletion_state(&[single_id], AgentDeletionState::Deleted)
            .await
            .expect("single deletion should complete");
        assert_eq!(
            runtime
                .begin_agent_subtree_deletion(&[single_id])
                .await
                .expect("completed deletion admission should resolve"),
            AgentDeletionAdmission::AlreadyDeleted
        );

        let blocked_id = ThreadId::new();
        runtime
            .set_agent_subtree_deletion_state(&[blocked_id], AgentDeletionState::Blocked)
            .await
            .expect("blocked deletion state should persist");
        assert_eq!(
            runtime
                .begin_agent_subtree_deletion(&[blocked_id])
                .await
                .expect("blocked deletion admission should resolve"),
            AgentDeletionAdmission::Conflict
        );
        let deleting_id = ThreadId::new();
        runtime
            .set_agent_subtree_deletion_state(&[deleting_id], AgentDeletionState::Deleting)
            .await
            .expect("deleting state should persist");
        assert_eq!(
            runtime
                .begin_agent_subtree_deletion(&[deleting_id])
                .await
                .expect("active deletion admission should resolve"),
            AgentDeletionAdmission::Conflict
        );

        let thread_ids = (0..=AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        assert_eq!(
            runtime
                .begin_agent_subtree_deletion(&thread_ids)
                .await
                .expect("multi-chunk deletion admission should succeed"),
            AgentDeletionAdmission::Started
        );
        let (deleting_count, distinct_timestamps) = sqlx::query_as::<_, (i64, i64)>(
            r#"
SELECT COUNT(*), COUNT(DISTINCT updated_at_ms)
FROM agent_deletion_states
WHERE state = 'deleting'
  AND thread_id NOT IN (?, ?)
            "#,
        )
        .bind(deleting_id.to_string())
        .bind(single_id.to_string())
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("admission states should summarize");
        assert_eq!(deleting_count, thread_ids.len() as i64);
        assert_eq!(distinct_timestamps, 1);
    }

    #[tokio::test]
    async fn begin_agent_subtree_deletion_duplicate_input_errors_without_rows() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let same_chunk_duplicate_id = ThreadId::new();
        runtime
            .begin_agent_subtree_deletion(&[same_chunk_duplicate_id, same_chunk_duplicate_id])
            .await
            .expect_err("same-chunk duplicate input should violate the primary key");
        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("same-chunk admission rows should count");
        assert_eq!(row_count, 0);

        let duplicate_id = ThreadId::new();
        let mut thread_ids = (0..AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        thread_ids[0] = duplicate_id;
        thread_ids.push(duplicate_id);

        runtime
            .begin_agent_subtree_deletion(&thread_ids)
            .await
            .expect_err("cross-chunk duplicate input should violate the primary key");

        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("cross-chunk admission rows should count");
        assert_eq!(row_count, 0);
    }

    #[tokio::test]
    async fn begin_agent_subtree_deletion_rolls_back_prior_chunks_on_later_failure() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_ids = (0..=AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        let failing_thread_id = thread_ids[AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE];
        let trigger = format!(
            r#"
CREATE TRIGGER fail_agent_deletion_admission_insert
BEFORE INSERT ON agent_deletion_states
WHEN NEW.thread_id = '{failing_thread_id}'
BEGIN
    SELECT RAISE(ABORT, 'forced agent deletion admission failure');
END
            "#,
        );
        sqlx::query(trigger.as_str())
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should install");

        runtime
            .begin_agent_subtree_deletion(&thread_ids)
            .await
            .expect_err("second chunk should fail");

        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("admission rows should count");
        assert_eq!(row_count, 0);
    }

    #[tokio::test]
    async fn begin_agent_subtree_deletion_concurrent_sets_have_one_complete_winner() {
        let codex_home = unique_temp_dir();
        let first_runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("first state db should initialize");
        let second_runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("second state db should initialize");
        let same_set = vec![ThreadId::new(), ThreadId::new()];

        let (first_result, second_result) = tokio::join!(
            first_runtime.begin_agent_subtree_deletion(&same_set),
            second_runtime.begin_agent_subtree_deletion(&same_set),
        );
        let results = [
            first_result.expect("first same-set admission should resolve"),
            second_result.expect("second same-set admission should resolve"),
        ];
        assert_eq!(
            results
                .iter()
                .filter(|result| **result == AgentDeletionAdmission::Started)
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| **result == AgentDeletionAdmission::Conflict)
                .count(),
            1
        );
        for thread_id in &same_set {
            assert_eq!(
                first_runtime
                    .get_agent_deletion_state(*thread_id)
                    .await
                    .expect("same-set deletion state should load"),
                Some(AgentDeletionState::Deleting)
            );
        }

        let shared_id = ThreadId::new();
        let first_only_id = ThreadId::new();
        let second_only_id = ThreadId::new();
        let first_set = [shared_id, first_only_id];
        let second_set = [shared_id, second_only_id];
        let (first_result, second_result) = tokio::join!(
            first_runtime.begin_agent_subtree_deletion(&first_set),
            second_runtime.begin_agent_subtree_deletion(&second_set),
        );
        let first_result = first_result.expect("first overlap admission should resolve");
        let second_result = second_result.expect("second overlap admission should resolve");
        assert!(
            matches!(
                (first_result, second_result),
                (
                    AgentDeletionAdmission::Started,
                    AgentDeletionAdmission::Conflict
                ) | (
                    AgentDeletionAdmission::Conflict,
                    AgentDeletionAdmission::Started
                )
            ),
            "unexpected overlap results: {first_result:?}, {second_result:?}"
        );
        let winner_only_id = if first_result == AgentDeletionAdmission::Started {
            first_only_id
        } else {
            second_only_id
        };
        let loser_only_id = if first_result == AgentDeletionAdmission::Started {
            second_only_id
        } else {
            first_only_id
        };
        assert_eq!(
            first_runtime
                .get_agent_deletion_state(shared_id)
                .await
                .expect("shared deletion state should load"),
            Some(AgentDeletionState::Deleting)
        );
        assert_eq!(
            first_runtime
                .get_agent_deletion_state(winner_only_id)
                .await
                .expect("winner deletion state should load"),
            Some(AgentDeletionState::Deleting)
        );
        assert_eq!(
            first_runtime
                .get_agent_deletion_state(loser_only_id)
                .await
                .expect("loser deletion state should load"),
            None
        );
    }

    #[tokio::test]
    async fn extend_agent_subtree_deletion_preserves_validation_and_projection() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let claimed_id = ThreadId::new();
        assert!(
            runtime
                .extend_agent_subtree_deletion(&[], &[claimed_id])
                .await
                .expect_err("empty claimed set should fail")
                .to_string()
                .contains("must not be empty")
        );
        assert!(
            runtime
                .extend_agent_subtree_deletion(&[claimed_id], &[])
                .await
                .expect_err("empty expanded set should fail")
                .to_string()
                .contains("must not be empty")
        );
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(&[claimed_id], &[ThreadId::new()])
                .await
                .expect("claimed-not-expanded admission should resolve"),
            AgentDeletionAdmission::Conflict
        );
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(&[claimed_id], &[claimed_id])
                .await
                .expect("missing claimed admission should resolve"),
            AgentDeletionAdmission::Conflict
        );

        let blocked_id = ThreadId::new();
        let deleted_id = ThreadId::new();
        runtime
            .set_agent_subtree_deletion_state(&[blocked_id], AgentDeletionState::Blocked)
            .await
            .expect("blocked state should persist");
        runtime
            .set_agent_subtree_deletion_state(&[deleted_id], AgentDeletionState::Deleted)
            .await
            .expect("deleted state should persist");
        for thread_id in [blocked_id, deleted_id] {
            assert_eq!(
                runtime
                    .extend_agent_subtree_deletion(&[thread_id], &[thread_id])
                    .await
                    .expect("non-deleting claimed admission should resolve"),
                AgentDeletionAdmission::Conflict
            );
        }

        runtime
            .begin_agent_subtree_deletion(&[claimed_id])
            .await
            .expect("claimed state should persist");
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(
                    &[claimed_id, claimed_id],
                    &[claimed_id, claimed_id],
                )
                .await
                .expect("all-claimed extension should succeed"),
            AgentDeletionAdmission::Started
        );
        let existing_unclaimed_id = ThreadId::new();
        runtime
            .set_agent_subtree_deletion_state(&[existing_unclaimed_id], AgentDeletionState::Blocked)
            .await
            .expect("existing unclaimed state should persist");
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(&[claimed_id], &[claimed_id, existing_unclaimed_id],)
                .await
                .expect("existing unclaimed admission should resolve"),
            AgentDeletionAdmission::Conflict
        );

        let new_ids = [ThreadId::new(), ThreadId::new()];
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(
                    &[claimed_id],
                    &[claimed_id, new_ids[0], new_ids[1]],
                )
                .await
                .expect("mixed extension should succeed"),
            AgentDeletionAdmission::Started
        );
        for thread_id in new_ids {
            assert_eq!(
                runtime
                    .get_agent_deletion_state(thread_id)
                    .await
                    .expect("new extension state should load"),
                Some(AgentDeletionState::Deleting)
            );
        }
    }

    #[tokio::test]
    async fn extend_agent_subtree_deletion_duplicate_unclaimed_errors_without_new_rows() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let claimed_id = ThreadId::new();
        runtime
            .begin_agent_subtree_deletion(&[claimed_id])
            .await
            .expect("claimed state should persist");

        let same_chunk_duplicate_id = ThreadId::new();
        runtime
            .extend_agent_subtree_deletion(
                &[claimed_id],
                &[claimed_id, same_chunk_duplicate_id, same_chunk_duplicate_id],
            )
            .await
            .expect_err("same-chunk duplicate unclaimed input should fail");
        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("same-chunk extension rows should count");
        assert_eq!(row_count, 1);

        let duplicate_id = ThreadId::new();
        let mut expanded_thread_ids = vec![claimed_id, duplicate_id];
        expanded_thread_ids
            .extend((1..AGENT_DELETION_EXTENSION_INSERT_CHUNK_SIZE).map(|_| ThreadId::new()));
        expanded_thread_ids.push(duplicate_id);
        runtime
            .extend_agent_subtree_deletion(&[claimed_id], &expanded_thread_ids)
            .await
            .expect_err("cross-chunk duplicate unclaimed input should fail");
        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("cross-chunk extension rows should count");
        assert_eq!(row_count, 1);
    }

    #[tokio::test]
    async fn extend_agent_subtree_deletion_batches_with_one_timestamp_and_rolls_back_failures() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let claimed_id = ThreadId::new();
        runtime
            .begin_agent_subtree_deletion(&[claimed_id])
            .await
            .expect("claimed state should persist");
        let new_ids = (0..=AGENT_DELETION_EXTENSION_INSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        let failing_thread_id = new_ids[AGENT_DELETION_EXTENSION_INSERT_CHUNK_SIZE];
        let trigger = format!(
            r#"
CREATE TRIGGER fail_agent_deletion_extension_insert
BEFORE INSERT ON agent_deletion_states
WHEN NEW.thread_id = '{failing_thread_id}'
BEGIN
    SELECT RAISE(ABORT, 'forced agent deletion extension failure');
END
            "#,
        );
        sqlx::query(trigger.as_str())
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should install");
        let expanded_thread_ids = std::iter::once(claimed_id)
            .chain(new_ids.iter().copied())
            .collect::<Vec<_>>();

        runtime
            .extend_agent_subtree_deletion(&[claimed_id], &expanded_thread_ids)
            .await
            .expect_err("second extension chunk should fail");
        let row_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM agent_deletion_states")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("failed extension rows should count");
        assert_eq!(row_count, 1);

        sqlx::query("DROP TRIGGER fail_agent_deletion_extension_insert")
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should be removed");
        assert_eq!(
            runtime
                .extend_agent_subtree_deletion(&[claimed_id], &expanded_thread_ids)
                .await
                .expect("multi-chunk extension should succeed"),
            AgentDeletionAdmission::Started
        );
        let (new_count, distinct_timestamps) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT COUNT(*), COUNT(DISTINCT updated_at_ms) FROM agent_deletion_states WHERE thread_id != ?",
        )
        .bind(claimed_id.to_string())
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("new extension rows should summarize");
        assert_eq!(new_count, new_ids.len() as i64);
        assert_eq!(distinct_timestamps, 1);
    }

    #[tokio::test]
    async fn extend_agent_subtree_deletion_concurrent_sets_have_one_complete_winner() {
        let codex_home = unique_temp_dir();
        let first_runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("first state db should initialize");
        let second_runtime = StateRuntime::init(codex_home, "test-provider".to_string())
            .await
            .expect("second state db should initialize");
        let claimed_id = ThreadId::new();
        first_runtime
            .begin_agent_subtree_deletion(&[claimed_id])
            .await
            .expect("claimed state should persist");
        let claimed_set = [claimed_id];
        let same_new_ids = [ThreadId::new(), ThreadId::new()];
        let same_set = [claimed_id, same_new_ids[0], same_new_ids[1]];

        let (first_result, second_result) = tokio::join!(
            first_runtime.extend_agent_subtree_deletion(&claimed_set, &same_set),
            second_runtime.extend_agent_subtree_deletion(&claimed_set, &same_set),
        );
        let results = [
            first_result.expect("first same-set extension should resolve"),
            second_result.expect("second same-set extension should resolve"),
        ];
        assert_eq!(
            results
                .iter()
                .filter(|result| **result == AgentDeletionAdmission::Started)
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| **result == AgentDeletionAdmission::Conflict)
                .count(),
            1
        );
        for thread_id in same_new_ids {
            assert_eq!(
                first_runtime
                    .get_agent_deletion_state(thread_id)
                    .await
                    .expect("same-set extension state should load"),
                Some(AgentDeletionState::Deleting)
            );
        }

        let shared_id = ThreadId::new();
        let first_only_id = ThreadId::new();
        let second_only_id = ThreadId::new();
        let first_set = [claimed_id, shared_id, first_only_id];
        let second_set = [claimed_id, shared_id, second_only_id];
        let (first_result, second_result) = tokio::join!(
            first_runtime.extend_agent_subtree_deletion(&claimed_set, &first_set),
            second_runtime.extend_agent_subtree_deletion(&claimed_set, &second_set),
        );
        let first_result = first_result.expect("first overlap extension should resolve");
        let second_result = second_result.expect("second overlap extension should resolve");
        assert!(
            matches!(
                (first_result, second_result),
                (
                    AgentDeletionAdmission::Started,
                    AgentDeletionAdmission::Conflict
                ) | (
                    AgentDeletionAdmission::Conflict,
                    AgentDeletionAdmission::Started
                )
            ),
            "unexpected overlap results: {first_result:?}, {second_result:?}"
        );
        let winner_only_id = if first_result == AgentDeletionAdmission::Started {
            first_only_id
        } else {
            second_only_id
        };
        let loser_only_id = if first_result == AgentDeletionAdmission::Started {
            second_only_id
        } else {
            first_only_id
        };
        for thread_id in [shared_id, winner_only_id] {
            assert_eq!(
                first_runtime
                    .get_agent_deletion_state(thread_id)
                    .await
                    .expect("winner extension state should load"),
                Some(AgentDeletionState::Deleting)
            );
        }
        assert_eq!(
            first_runtime
                .get_agent_deletion_state(loser_only_id)
                .await
                .expect("loser extension state should load"),
            None
        );
    }

    #[tokio::test]
    async fn delete_thread_subtree_preserves_count_duplicates_missing_and_tombstone_updates() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        assert_eq!(
            runtime
                .delete_thread_subtree(&[])
                .await
                .expect("empty subtree deletion should succeed"),
            0
        );

        let single_id = ThreadId::new();
        let single_metadata =
            test_thread_metadata(&codex_home, single_id, codex_home.join("single"));
        runtime
            .upsert_thread(&single_metadata)
            .await
            .expect("single thread should persist");
        assert_eq!(
            runtime
                .delete_thread_subtree(&[single_id])
                .await
                .expect("single subtree deletion should succeed"),
            1
        );
        assert_eq!(
            runtime
                .get_agent_deletion_state(single_id)
                .await
                .expect("single tombstone should load"),
            Some(AgentDeletionState::Deleted)
        );

        let thread_ids = [ThreadId::new(), ThreadId::new(), ThreadId::new()];
        for (position, thread_id) in thread_ids.iter().copied().enumerate() {
            let metadata = test_thread_metadata(
                &codex_home,
                thread_id,
                codex_home.join(format!("multi-{position}")),
            );
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("multi thread should persist");
        }
        runtime
            .set_agent_subtree_deletion_state(&thread_ids[..1], AgentDeletionState::Deleting)
            .await
            .expect("deleting state should persist");
        runtime
            .set_agent_subtree_deletion_state(&thread_ids[1..2], AgentDeletionState::Blocked)
            .await
            .expect("blocked state should persist");
        runtime
            .set_agent_subtree_deletion_state(&thread_ids[2..], AgentDeletionState::Deleted)
            .await
            .expect("deleted state should persist");
        let missing_id = ThreadId::new();
        let input = [
            thread_ids[0],
            thread_ids[1],
            thread_ids[0],
            missing_id,
            missing_id,
            thread_ids[2],
        ];

        assert_eq!(
            runtime
                .delete_thread_subtree(&input)
                .await
                .expect("multi subtree deletion should succeed"),
            3
        );
        let mut timestamps = HashSet::new();
        for thread_id in [thread_ids[0], thread_ids[1], thread_ids[2], missing_id] {
            assert_eq!(
                runtime
                    .get_agent_deletion_state(thread_id)
                    .await
                    .expect("deleted tombstone should load"),
                Some(AgentDeletionState::Deleted)
            );
            let timestamp = sqlx::query_scalar::<_, i64>(
                "SELECT updated_at_ms FROM agent_deletion_states WHERE thread_id = ?",
            )
            .bind(thread_id.to_string())
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("tombstone timestamp should load");
            timestamps.insert(timestamp);
        }
        assert_eq!(timestamps.len(), 1);
    }

    #[tokio::test]
    async fn delete_thread_subtree_rolls_back_deletes_and_tombstones_on_later_failure() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_ids = (0..=DELETED_TOMBSTONES_UPSERT_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        for (position, thread_id) in thread_ids.iter().copied().enumerate() {
            let metadata = test_thread_metadata(
                &codex_home,
                thread_id,
                codex_home.join(format!("rollback-{position}")),
            );
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("rollback thread should persist");
        }
        for (range, state) in [
            (0..34, AgentDeletionState::Deleting),
            (34..68, AgentDeletionState::Blocked),
            (68..thread_ids.len(), AgentDeletionState::Deleted),
        ] {
            runtime
                .set_agent_subtree_deletion_state(&thread_ids[range], state)
                .await
                .expect("original deletion states should persist");
        }
        let failing_thread_id = thread_ids[DELETED_TOMBSTONES_UPSERT_CHUNK_SIZE];
        let trigger = format!(
            r#"
CREATE TRIGGER fail_deleted_tombstone_update
BEFORE UPDATE ON agent_deletion_states
WHEN NEW.thread_id = '{failing_thread_id}' AND NEW.state = 'deleted'
BEGIN
    SELECT RAISE(ABORT, 'forced deleted tombstone failure');
END
            "#,
        );
        sqlx::query(trigger.as_str())
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should install");

        runtime
            .delete_thread_subtree(&thread_ids)
            .await
            .expect_err("second tombstone chunk should fail");

        let thread_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM threads")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("threads should count");
        assert_eq!(thread_count, thread_ids.len() as i64);
        for (state, expected) in [("deleting", 34_i64), ("blocked", 34), ("deleted", 33)] {
            let count = sqlx::query_scalar::<_, i64>(
                "SELECT COUNT(*) FROM agent_deletion_states WHERE state = ?",
            )
            .bind(state)
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("original deletion states should count");
            assert_eq!(count, expected);
        }

        sqlx::query("DROP TRIGGER fail_deleted_tombstone_update")
            .execute(runtime.pool.as_ref())
            .await
            .expect("failure trigger should be removed");
        assert_eq!(
            runtime
                .delete_thread_subtree(&thread_ids)
                .await
                .expect("multi-chunk subtree deletion should succeed"),
            thread_ids.len() as u64
        );
        let thread_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM threads")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("deleted threads should count");
        assert_eq!(thread_count, 0);
        let (deleted_count, distinct_timestamps) = sqlx::query_as::<_, (i64, i64)>(
            "SELECT COUNT(*), COUNT(DISTINCT updated_at_ms) FROM agent_deletion_states WHERE state = 'deleted'",
        )
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("deleted tombstones should summarize");
        assert_eq!(deleted_count, thread_ids.len() as i64);
        assert_eq!(distinct_timestamps, 1);
    }

    #[tokio::test]
    async fn delete_thread_subtree_rolls_back_when_later_thread_chunk_fails() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_ids = (0..=THREAD_SUBTREE_DELETE_CHUNK_SIZE)
            .map(|_| ThreadId::new())
            .collect::<Vec<_>>();
        for (position, thread_id) in thread_ids.iter().copied().enumerate() {
            let metadata = test_thread_metadata(
                &codex_home,
                thread_id,
                codex_home.join(format!("thread-rollback-{position}")),
            );
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("thread rollback thread should persist");
        }
        runtime
            .set_agent_subtree_deletion_state(&thread_ids, AgentDeletionState::Blocked)
            .await
            .expect("original blocked states should persist");
        let failing_thread_id = thread_ids[THREAD_SUBTREE_DELETE_CHUNK_SIZE];
        let trigger = format!(
            r#"
CREATE TRIGGER fail_later_thread_delete_chunk
BEFORE DELETE ON threads
WHEN OLD.id = '{failing_thread_id}'
BEGIN
    SELECT RAISE(ABORT, 'forced thread delete failure');
END
            "#,
        );
        sqlx::query(trigger.as_str())
            .execute(runtime.pool.as_ref())
            .await
            .expect("thread failure trigger should install");

        runtime
            .delete_thread_subtree(&thread_ids)
            .await
            .expect_err("second thread chunk should fail");

        let thread_count = sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM threads")
            .fetch_one(runtime.pool.as_ref())
            .await
            .expect("rolled back threads should count");
        assert_eq!(thread_count, thread_ids.len() as i64);
        let blocked_count = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM agent_deletion_states WHERE state = 'blocked'",
        )
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("rolled back blocked states should count");
        assert_eq!(blocked_count, thread_ids.len() as i64);
    }

    #[tokio::test]
    async fn persist_dynamic_tools_preserves_first_write_and_fills_missing_positions() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");

        runtime
            .persist_dynamic_tools(thread_id, None)
            .await
            .expect("missing tools should be a no-op");
        runtime
            .persist_dynamic_tools(thread_id, Some(&[]))
            .await
            .expect("empty tools should be a no-op");
        assert_eq!(
            runtime
                .get_dynamic_tools(thread_id)
                .await
                .expect("dynamic tools should load"),
            None
        );

        let first = vec![dynamic_tool(0, Some("first".to_string()))];
        runtime
            .persist_dynamic_tools(thread_id, Some(&first))
            .await
            .expect("first dynamic tool should persist");

        let later = vec![
            dynamic_tool(0, Some("replacement".to_string())),
            dynamic_tool(1, None),
            dynamic_tool(2, Some("later".to_string())),
        ];
        runtime
            .persist_dynamic_tools(thread_id, Some(&later))
            .await
            .expect("missing positions should persist");

        assert_eq!(
            runtime
                .get_dynamic_tools(thread_id)
                .await
                .expect("dynamic tools should load"),
            Some(vec![first[0].clone(), later[1].clone(), later[2].clone()])
        );
    }

    #[tokio::test]
    async fn persist_dynamic_tools_batches_more_than_one_chunk_in_position_order() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");
        let tools = (0..=DYNAMIC_TOOLS_INSERT_CHUNK_SIZE)
            .map(|position| {
                let namespace = (position % 3 == 0).then(|| format!("namespace-{position}"));
                dynamic_tool(position, namespace)
            })
            .collect::<Vec<_>>();

        runtime
            .persist_dynamic_tools(thread_id, Some(&tools))
            .await
            .expect("all dynamic tool chunks should persist");

        assert_eq!(
            runtime
                .get_dynamic_tools(thread_id)
                .await
                .expect("dynamic tools should load"),
            Some(tools.clone())
        );
    }

    #[tokio::test]
    async fn set_thread_status_updates_canonical_and_legacy_columns_atomically() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");
        let status = ThreadLifecycleStatus::Active {
            active_flags: vec![protocol::protocol::ThreadLifecycleActiveFlag::Running],
        };

        assert!(
            runtime
                .set_thread_status(thread_id, Some(&status))
                .await
                .expect("status update should succeed")
        );

        let (thread_status, last_run_status): (Option<String>, Option<String>) =
            sqlx::query_as("SELECT thread_status, last_run_status FROM threads WHERE id = ?")
                .bind(thread_id.to_string())
                .fetch_one(runtime.pool.as_ref())
                .await
                .expect("status columns should load");
        let expected = serde_json::to_string(&status).expect("status should serialize");
        assert_eq!(thread_status.as_deref(), Some(expected.as_str()));
        assert_eq!(last_run_status.as_deref(), Some(expected.as_str()));
    }

    #[tokio::test]
    async fn late_rollout_metadata_cannot_overwrite_lifecycle_owner() {
        use protocol::protocol::ThreadLifecycleActiveFlag;
        use protocol::protocol::ThreadLifecycleFinalStatus;
        use protocol::protocol::ThreadLifecycleWaitReason;

        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize state");
        let active = ThreadLifecycleStatus::Active {
            active_flags: vec![ThreadLifecycleActiveFlag::Running],
        };
        for outcome in [
            ThreadLifecycleStatus::Final { result: ThreadLifecycleFinalStatus::Interrupted },
            ThreadLifecycleStatus::completed(Some("done".to_string())),
            ThreadLifecycleStatus::Waiting { reason: ThreadLifecycleWaitReason::Command },
            ThreadLifecycleStatus::Waiting { reason: ThreadLifecycleWaitReason::Child },
        ] {
            let id = ThreadId::new();
            let initial = test_thread_metadata(&codex_home, id, codex_home.clone());
            runtime.upsert_thread(&initial).await.expect("insert metadata");
            runtime.set_thread_status(id, Some(&active)).await.expect("start turn");

            // This is the read/write ordering in apply_rollout_items: the metadata
            // is read first, then lifecycle finishes while rollout IO is awaiting.
            let mut stale = runtime.get_thread(id).await.unwrap().unwrap();
            assert_eq!(stale.thread_status, Some(active.clone()));
            runtime.set_thread_status(id, Some(&outcome)).await.expect("finish or wait");
            stale.title = "late rollout title".to_string();
            runtime.upsert_thread(&stale).await.expect("late rollout flush");
            let current = runtime.get_thread(id).await.unwrap().unwrap();
            assert_eq!(current.title, "late rollout title");
            assert_eq!(current.thread_status, Some(outcome.clone()));
            let columns: (String, String) = sqlx::query_as(
                "SELECT thread_status, last_run_status FROM threads WHERE id = ?",
            )
            .bind(id.to_string())
            .fetch_one(runtime.pool.as_ref())
            .await
            .unwrap();
            let expected = serde_json::to_string(&outcome).unwrap();
            assert_eq!(columns, (expected.clone(), expected));

            // A real new turn still owns the right to become Active. An older
            // terminal snapshot cannot turn that new work back into a final.
            runtime.set_thread_status(id, Some(&active)).await.expect("new turn");
            runtime.upsert_thread(&current).await.expect("older terminal snapshot");
            assert_eq!(
                runtime.get_thread(id).await.unwrap().unwrap().thread_status,
                Some(active.clone()),
            );
            runtime.set_thread_status(id, None).await.expect("clear owner status");
            runtime.upsert_thread(&stale).await.expect("late active after clear");
            assert_eq!(runtime.get_thread(id).await.unwrap().unwrap().thread_status, None);
        }
    }

    #[tokio::test]
    async fn metadata_initializes_new_thread_status_but_does_not_own_existing_status() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("initialize state");
        let id = ThreadId::new();
        let mut initial = test_thread_metadata(&codex_home, id, codex_home.clone());
        let initial_status = ThreadLifecycleStatus::completed(Some("initial snapshot".to_string()));
        initial.thread_status = Some(initial_status.clone());
        runtime.upsert_thread(&initial).await.expect("initialize missing thread");
        assert_eq!(
            runtime.get_thread(id).await.unwrap().unwrap().thread_status,
            Some(initial_status.clone()),
        );
        initial.thread_status = None;
        initial.title = "normal metadata update".to_string();
        runtime.upsert_thread(&initial).await.expect("metadata-only snapshot");
        let loaded = runtime.get_thread(id).await.unwrap().unwrap();
        assert_eq!(loaded.title, initial.title);
        assert_eq!(loaded.thread_status, Some(initial_status));
    }

    #[tokio::test]
    async fn repair_settles_only_archived_active_threads_with_missing_rollout() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let active = ThreadLifecycleStatus::Active {
            active_flags: vec![protocol::protocol::ThreadLifecycleActiveFlag::Running],
        };
        let interrupted = ThreadLifecycleStatus::Final {
            result: protocol::protocol::ThreadLifecycleFinalStatus::Interrupted,
        };

        // Archived + active + rollout missing: stale, must be settled.
        let stale = ThreadId::new();
        let mut stale_metadata = test_thread_metadata(&codex_home, stale, codex_home.clone());
        stale_metadata.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&stale_metadata)
            .await
            .expect("insert stale row");
        runtime
            .set_thread_status(stale, Some(&active))
            .await
            .expect("mark stale active");

        // Archived + active + rollout present: a real in-flight archive, untouched.
        let live_archive = ThreadId::new();
        let mut live_archive_metadata =
            test_thread_metadata(&codex_home, live_archive, codex_home.clone());
        tokio::fs::write(&live_archive_metadata.rollout_path, b"{}\n")
            .await
            .expect("write rollout");
        live_archive_metadata.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&live_archive_metadata)
            .await
            .expect("insert archived row with rollout");
        runtime
            .set_thread_status(live_archive, Some(&active))
            .await
            .expect("mark archived row active");

        // Active + active + rollout missing: not archived, must be untouched.
        let active_thread = ThreadId::new();
        let active_metadata = test_thread_metadata(&codex_home, active_thread, codex_home.clone());
        runtime
            .upsert_thread(&active_metadata)
            .await
            .expect("insert active row");
        runtime
            .set_thread_status(active_thread, Some(&active))
            .await
            .expect("mark active row active");

        let repaired = runtime
            .repair_archived_active_threads_without_rollout()
            .await
            .expect("repair should succeed");
        assert_eq!(repaired, 1);
        assert_eq!(
            runtime.get_thread(stale).await.unwrap().unwrap().thread_status,
            Some(interrupted.clone()),
        );
        assert_eq!(
            runtime
                .get_thread(live_archive)
                .await
                .unwrap()
                .unwrap()
                .thread_status,
            Some(active.clone()),
        );
        assert_eq!(
            runtime
                .get_thread(active_thread)
                .await
                .unwrap()
                .unwrap()
                .thread_status,
            Some(active),
        );

        // Idempotent: the settled row no longer matches the repair predicate.
        assert_eq!(
            runtime
                .repair_archived_active_threads_without_rollout()
                .await
                .expect("second repair should succeed"),
            0,
        );
    }

    #[tokio::test]
    async fn upsert_thread_round_trips_atomic_run_config_with_explicit_default_tier() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        let run_config = ThreadRunConfig {
            model: "gpt-6".to_string(),
            model_provider: "openai".to_string(),
            reasoning_effort: Some(protocol::openai_models::ReasoningEffort::HIGH),
            service_tier: None,
        };
        metadata.run_config = Some(run_config.clone());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread metadata should persist");

        let restored = runtime
            .get_thread(thread_id)
            .await
            .expect("thread lookup should succeed")
            .expect("thread metadata");
        assert_eq!(restored.run_config, Some(run_config));
    }

    #[tokio::test]
    async fn upsert_thread_keeps_creation_memory_mode_for_existing_rows() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000123").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());

        runtime
            .upsert_thread_with_creation_memory_mode(&metadata, Some("disabled"))
            .await
            .expect("initial insert should succeed");

        let memory_mode: String =
            sqlx::query_scalar("SELECT memory_mode FROM threads WHERE id = ?")
                .bind(thread_id.to_string())
                .fetch_one(runtime.pool.as_ref())
                .await
                .expect("memory mode should be readable");
        assert_eq!(memory_mode, "disabled");

        metadata.title = "updated title".to_string();
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("upsert should succeed");

        let memory_mode: String =
            sqlx::query_scalar("SELECT memory_mode FROM threads WHERE id = ?")
                .bind(thread_id.to_string())
                .fetch_one(runtime.pool.as_ref())
                .await
                .expect("memory mode should remain readable");
        assert_eq!(memory_mode, "disabled");
    }

    #[tokio::test]
    async fn initial_title_can_replace_legacy_first_message_fallback_once() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000129").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.first_user_message = Some("First accepted message".to_string());
        metadata.title = "First accepted message".to_string();
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread insert should succeed");

        assert!(
            runtime
                .set_thread_title_if_absent(thread_id, "First accepted message")
                .await
                .expect("legacy fallback should be replaceable")
        );
        assert!(
            !runtime
                .set_thread_title_if_absent(thread_id, "Competing chat title")
                .await
                .expect("persisted title should remain stable")
        );
        metadata.title = "Later rollout fallback".to_string();
        metadata.preview = Some("Later rollout fallback".to_string());
        metadata.first_user_message = Some("Later rollout fallback".to_string());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("rollout reconciliation should preserve initialized title");
        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread lookup should succeed")
            .expect("thread should exist");
        assert_eq!(persisted.title, "First accepted message");
        assert!(persisted.title_initialized);
    }

    #[tokio::test]
    async fn list_thread_subscription_states_preserves_active_empty_and_archive_authority() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let active_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000124").expect("valid thread id");
        let cleared_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000125").expect("valid thread id");
        let missing_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000126").expect("valid thread id");
        let archived_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000127").expect("valid thread id");
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "sub_command".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: Some("poll".to_string()),
        }];
        let mut active = test_thread_metadata(&codex_home, active_id, codex_home.clone());
        active.subscriptions = Some(subscriptions.clone());
        runtime
            .upsert_thread(&active)
            .await
            .expect("active thread insert should succeed");
        let mut cleared = test_thread_metadata(&codex_home, cleared_id, codex_home.clone());
        cleared.subscriptions = Some(Vec::new());
        runtime
            .upsert_thread(&cleared)
            .await
            .expect("cleared thread insert should succeed");
        let missing = test_thread_metadata(&codex_home, missing_id, codex_home.clone());
        runtime
            .upsert_thread(&missing)
            .await
            .expect("missing snapshot thread insert should succeed");
        let mut archived = test_thread_metadata(&codex_home, archived_id, codex_home.clone());
        archived.subscriptions = Some(subscriptions.clone());
        archived.archived_at = Some(Utc::now());
        runtime
            .upsert_thread(&archived)
            .await
            .expect("archived thread insert should succeed");

        assert_eq!(
            runtime
                .get_thread_subscriptions(active_id)
                .await
                .expect("active subscriptions should load"),
            Some(subscriptions)
        );
        assert_eq!(
            runtime
                .get_thread_subscriptions(cleared_id)
                .await
                .expect("cleared subscriptions should load"),
            Some(Vec::new())
        );
        let states = runtime
            .list_thread_subscription_states()
            .await
            .expect("subscription states should list");
        assert_eq!(states.len(), 2);
        assert!(states.contains(&(active_id, true)));
        assert!(states.contains(&(cleared_id, false)));
        assert!(
            !states
                .iter()
                .any(|(thread_id, _)| { *thread_id == missing_id || *thread_id == archived_id })
        );
    }

    #[tokio::test]
    async fn list_thread_subscription_states_fails_on_invalid_subscription_snapshots() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000128").expect("valid thread id");
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread insert should succeed");
        for invalid_snapshot in ["not-json", "{}", "null", "\"text\""] {
            sqlx::query("UPDATE threads SET subscriptions = ? WHERE id = ?")
                .bind(invalid_snapshot)
                .bind(thread_id.to_string())
                .execute(runtime.pool.as_ref())
                .await
                .expect("invalid subscription fixture should persist");

            assert!(
                runtime.list_thread_subscription_states().await.is_err(),
                "snapshot should fail closed: {invalid_snapshot}"
            );
        }
    }

    #[tokio::test]
    async fn upsert_thread_preserves_existing_subscription_snapshot_when_omitted() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000126").expect("valid thread id");
        let subscriptions = vec![PersistedSubscription::EventCommand {
            subscription_id: "sub_command".to_string(),
            command: "tail -f log".to_string(),
            cwd: None,
            label: Some("poll".to_string()),
        }];
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.subscriptions = Some(subscriptions.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial thread insert should succeed");

        metadata.title = "rollout repair without subscription state".to_string();
        metadata.subscriptions = None;
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("omitted subscription update should succeed");

        assert_eq!(
            runtime
                .get_thread_subscriptions(thread_id)
                .await
                .expect("subscriptions should load"),
            Some(subscriptions)
        );
    }

    #[tokio::test]
    async fn list_threads_updated_after_returns_oldest_changes_first() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let older_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000001").expect("valid thread id");
        let middle_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000002").expect("valid thread id");
        let newer_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000003").expect("valid thread id");
        let older_updated_at =
            DateTime::<Utc>::from_timestamp(1_700_000_100, 0).expect("valid older timestamp");
        let newer_updated_at =
            DateTime::<Utc>::from_timestamp(1_700_000_200, 0).expect("valid newer timestamp");

        for (thread_id, updated_at) in [
            (older_id, older_updated_at),
            (newer_id, newer_updated_at),
            (middle_id, newer_updated_at),
        ] {
            let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
            metadata.updated_at = updated_at;
            metadata.first_user_message = Some("hello".to_string());
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("thread insert should succeed");
        }

        let anchor = Anchor {
            ts: older_updated_at,
            id: Some(older_id),
        };
        let model_providers = ["test-provider".to_string()];
        let page = runtime
            .list_threads(
                /*page_size*/ 1,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: Some(&model_providers),
                    cwd_filters: None,
                    anchor: Some(&anchor),
                    sort_key: SortKey::UpdatedAt,
                    sort_direction: SortDirection::Asc,
                    search_term: None,
                },
            )
            .await
            .expect("list should succeed");

        let ids = page.items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!(ids, vec![newer_id]);
        assert_eq!(
            page.next_anchor,
            Some(Anchor {
                ts: DateTime::<Utc>::from_timestamp_millis(1_700_000_200_000)
                    .expect("valid timestamp"),
                id: Some(newer_id),
            })
        );

        let page = runtime
            .list_threads(
                /*page_size*/ 1,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: Some(&model_providers),
                    cwd_filters: None,
                    anchor: page.next_anchor.as_ref(),
                    sort_key: SortKey::UpdatedAt,
                    sort_direction: SortDirection::Asc,
                    search_term: None,
                },
            )
            .await
            .expect("second page should succeed");

        let ids = page.items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!(ids, vec![middle_id]);
        assert_eq!(page.next_anchor, None);
    }

    #[tokio::test]
    async fn list_threads_created_at_orders_by_updated_at_when_they_differ() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let ids = [
            ThreadId::from_string("00000000-0000-0000-0000-000000000211").expect("valid thread id"),
            ThreadId::from_string("00000000-0000-0000-0000-000000000212").expect("valid thread id"),
            ThreadId::from_string("00000000-0000-0000-0000-000000000213").expect("valid thread id"),
        ];
        // Creation order and update order are deliberately reversed, so ordering
        // by `updated_at` is observably different from ordering by `created_at`.
        let rows = [
            (ids[0], 1_700_000_100, 1_700_000_900),
            (ids[1], 1_700_000_200, 1_700_000_800),
            (ids[2], 1_700_000_300, 1_700_000_700),
        ];
        for (thread_id, created_at, updated_at) in rows {
            let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
            metadata.created_at =
                DateTime::<Utc>::from_timestamp(created_at, 0).expect("created timestamp");
            metadata.updated_at =
                DateTime::<Utc>::from_timestamp(updated_at, 0).expect("updated timestamp");
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("thread insert should succeed");
        }

        let first_page = runtime
            .list_threads(
                /*page_size*/ 2,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: None,
                    anchor: None,
                    sort_key: SortKey::CreatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("first page should succeed");
        let first_page_ids = first_page
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>();
        assert_eq!(first_page_ids, vec![ids[0], ids[1]]);
        assert_eq!(
            first_page.next_anchor,
            Some(Anchor {
                ts: DateTime::<Utc>::from_timestamp(1_700_000_800, 0).expect("anchor timestamp"),
                id: Some(ids[1]),
            })
        );

        let second_page = runtime
            .list_threads(
                /*page_size*/ 2,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: None,
                    anchor: first_page.next_anchor.as_ref(),
                    sort_key: SortKey::CreatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("second page should succeed");
        assert_eq!(
            second_page
                .items
                .iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            vec![ids[2]]
        );
        assert_eq!(second_page.next_anchor, None);
    }

    #[tokio::test]
    async fn list_threads_created_at_paginates_across_same_timestamp() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let created_at =
            DateTime::<Utc>::from_timestamp(1_700_000_300, 0).expect("valid timestamp");
        let ids = [
            ThreadId::from_string("00000000-0000-0000-0000-000000000201").expect("valid thread id"),
            ThreadId::from_string("00000000-0000-0000-0000-000000000202").expect("valid thread id"),
            ThreadId::from_string("00000000-0000-0000-0000-000000000203").expect("valid thread id"),
        ];
        for thread_id in ids {
            let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
            metadata.created_at = created_at;
            metadata.updated_at = created_at;
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("thread insert should succeed");
        }

        let first_page = runtime
            .list_threads(
                /*page_size*/ 2,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: None,
                    anchor: None,
                    sort_key: SortKey::CreatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("first page should succeed");

        let first_page_ids = first_page
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>();
        assert_eq!(first_page_ids, vec![ids[2], ids[1]]);
        // `CreatedAt` now orders by the same mtime clock as `UpdatedAt`, so the
        // page anchor carries the item's `updated_at`, not its `created_at`.
        assert_eq!(
            first_page.next_anchor,
            Some(Anchor {
                ts: first_page.items[1].updated_at,
                id: Some(ids[1]),
            })
        );

        let second_page = runtime
            .list_threads(
                /*page_size*/ 2,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: None,
                    anchor: first_page.next_anchor.as_ref(),
                    sort_key: SortKey::CreatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("second page should succeed");

        let second_page_ids = second_page
            .items
            .iter()
            .map(|item| item.id)
            .collect::<Vec<_>>();
        assert_eq!(second_page_ids, vec![ids[0]]);
        assert_eq!(second_page.next_anchor, None);
    }

    #[tokio::test]
    async fn list_threads_filters_by_cwd() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let first_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000101").expect("valid thread id");
        let second_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000102").expect("valid thread id");
        let other_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000103").expect("valid thread id");
        let first_cwd = codex_home.join("first");
        let second_cwd = codex_home.join("second");
        let other_cwd = codex_home.join("other");

        for (thread_id, cwd, updated_at) in [
            (first_id, first_cwd.clone(), 1_700_000_100),
            (second_id, second_cwd.clone(), 1_700_000_300),
            (other_id, other_cwd, 1_700_000_500),
        ] {
            let mut metadata = test_thread_metadata(&codex_home, thread_id, cwd);
            metadata.updated_at =
                DateTime::<Utc>::from_timestamp(updated_at, 0).expect("valid timestamp");
            runtime
                .upsert_thread(&metadata)
                .await
                .expect("thread insert should succeed");
        }

        let cwd_filters = vec![first_cwd, second_cwd];
        let page = runtime
            .list_threads(
                /*page_size*/ 10,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: Some(cwd_filters.as_slice()),
                    anchor: None,
                    sort_key: SortKey::UpdatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("list should succeed");

        let ids = page.items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!(ids, vec![second_id, first_id]);

        let page = runtime
            .list_threads(
                /*page_size*/ 10,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: Some(&[]),
                    anchor: None,
                    sort_key: SortKey::UpdatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("list with empty cwd filters should succeed");

        assert_eq!(page.items, Vec::new());
    }

    #[tokio::test]
    async fn list_threads_includes_threads_with_empty_preview() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000104").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.preview = None;
        metadata.first_user_message = None;
        metadata.title = String::new();

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("thread insert should succeed");

        let page = runtime
            .list_threads(
                /*page_size*/ 10,
                ThreadFilterOptions {
                    archived_only: false,
                    allowed_sources: &[],
                    model_providers: None,
                    cwd_filters: None,
                    anchor: None,
                    sort_key: SortKey::UpdatedAt,
                    sort_direction: SortDirection::Desc,
                    search_term: None,
                },
            )
            .await
            .expect("list should succeed");

        let ids = page.items.iter().map(|item| item.id).collect::<Vec<_>>();
        assert_eq!(ids, vec![thread_id]);
    }

    #[tokio::test]
    async fn apply_rollout_items_restores_memory_mode_from_session_meta() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000456").expect("valid thread id");
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let builder = ThreadMetadataBuilder::new(
            thread_id,
            metadata.rollout_path.clone(),
            metadata.created_at,
            SessionSource::Cli,
        );
        let items = vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: thread_id,
                forked_from_id: None,
                timestamp: metadata.created_at.to_rfc3339(),
                cwd: PathBuf::new(),
                originator: String::new(),
                cli_version: String::new(),
                source: SessionSource::Cli,
                thread_source: None,
                root_thread_mode: None,
                agent_nickname: None,
                agent_role: None,
                model_provider: None,
                base_instructions: None,
                dynamic_tools: None,
                subscriptions: None,
                memory_mode: Some("polluted".to_string()),
            },
            git: None,
        })];

        runtime
            .apply_rollout_items(
                &builder, &items, /*new_thread_memory_mode*/ None,
                /*updated_at_override*/ None,
            )
            .await
            .expect("apply_rollout_items should succeed");

        let memory_mode = runtime
            .get_thread_memory_mode(thread_id)
            .await
            .expect("memory mode should load");
        assert_eq!(memory_mode.as_deref(), Some("polluted"));
    }

    #[tokio::test]
    async fn apply_rollout_items_preserves_existing_git_branch_and_fills_missing_git_fields() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000457").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.git_branch = Some("sqlite-branch".to_string());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let created_at = metadata.created_at.to_rfc3339();
        let builder = ThreadMetadataBuilder::new(
            thread_id,
            metadata.rollout_path.clone(),
            metadata.created_at,
            SessionSource::Cli,
        );
        let items = vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: thread_id,
                forked_from_id: None,
                timestamp: created_at,
                cwd: PathBuf::new(),
                originator: String::new(),
                cli_version: String::new(),
                source: SessionSource::Cli,
                thread_source: None,
                root_thread_mode: None,
                agent_nickname: None,
                agent_role: None,
                model_provider: None,
                base_instructions: None,
                dynamic_tools: None,
                subscriptions: None,
                memory_mode: None,
            },
            git: Some(GitInfo {
                commit_hash: Some(git_info::GitSha::new("rollout-sha")),
                branch: Some("rollout-branch".to_string()),
                repository_url: Some("git@example.com:openai/codex.git".to_string()),
            }),
        })];

        runtime
            .apply_rollout_items(
                &builder, &items, /*new_thread_memory_mode*/ None,
                /*updated_at_override*/ None,
            )
            .await
            .expect("apply_rollout_items should succeed");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.git_sha.as_deref(), Some("rollout-sha"));
        assert_eq!(persisted.git_branch.as_deref(), Some("sqlite-branch"));
        assert_eq!(
            persisted.git_origin_url.as_deref(),
            Some("git@example.com:openai/codex.git")
        );
    }

    #[tokio::test]
    async fn apply_rollout_items_prefers_rollout_subscriptions_over_stored_snapshot() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000459").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.subscriptions = Some(vec![PersistedSubscription::EventCommand {
            subscription_id: "stored".to_string(),
            command: "stored-command".to_string(),
            cwd: None,
            label: None,
        }]);
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let created_at = metadata.created_at.to_rfc3339();
        let builder = ThreadMetadataBuilder::new(
            thread_id,
            metadata.rollout_path.clone(),
            metadata.created_at,
            SessionSource::Cli,
        );
        let items = vec![RolloutItem::SessionMeta(SessionMetaLine {
            meta: SessionMeta {
                id: thread_id,
                forked_from_id: None,
                timestamp: created_at,
                cwd: PathBuf::new(),
                originator: String::new(),
                cli_version: String::new(),
                source: SessionSource::Cli,
                thread_source: None,
                root_thread_mode: None,
                agent_nickname: None,
                agent_role: None,
                model_provider: None,
                base_instructions: None,
                dynamic_tools: None,
                subscriptions: Some(vec![PersistedSubscription::EventCommand {
                    subscription_id: "rollout".to_string(),
                    command: "rollout-command".to_string(),
                    cwd: None,
                    label: None,
                }]),
                memory_mode: None,
            },
            git: None,
        })];

        runtime
            .apply_rollout_items(
                &builder, &items, /*new_thread_memory_mode*/ None,
                /*updated_at_override*/ None,
            )
            .await
            .expect("apply_rollout_items should succeed");

        let persisted = runtime
            .get_thread_subscriptions(thread_id)
            .await
            .expect("subscriptions should load")
            .expect("subscriptions should exist");
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0], items_subscription(&items));
    }

    fn items_subscription(items: &[RolloutItem]) -> PersistedSubscription {
        match &items[0] {
            RolloutItem::SessionMeta(meta) => meta
                .meta
                .subscriptions
                .as_ref()
                .and_then(|subscriptions| subscriptions.first().cloned())
                .expect("rollout subscription"),
            _ => panic!("expected session meta"),
        }
    }

    #[tokio::test]
    async fn upsert_thread_preserves_existing_git_fields_atomically() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000458").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.git_sha = Some("sqlite-sha".to_string());
        metadata.git_branch = Some("sqlite-branch".to_string());
        metadata.git_origin_url = Some("git@example.com:openai/codex.git".to_string());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let mut rollout_metadata = metadata.clone();
        rollout_metadata.git_sha = Some("rollout-sha".to_string());
        rollout_metadata.git_branch = Some("rollout-branch".to_string());
        rollout_metadata.git_origin_url = Some("https://example.com/repo.git".to_string());

        runtime
            .upsert_thread(&rollout_metadata)
            .await
            .expect("rollout upsert should succeed");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.git_sha.as_deref(), Some("sqlite-sha"));
        assert_eq!(persisted.git_branch.as_deref(), Some("sqlite-branch"));
        assert_eq!(
            persisted.git_origin_url.as_deref(),
            Some("git@example.com:openai/codex.git")
        );
    }

    #[tokio::test]
    async fn apply_rollout_items_keeps_a_reconciled_run_config() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000459").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        // The stored row is the reconciled one: the model columns agree with it.
        metadata.model = Some("live-model".to_string());
        metadata.model_provider = "live-provider".to_string();
        metadata.reasoning_effort = None;
        metadata.run_config = Some(ThreadRunConfig {
            model: "live-model".to_string(),
            model_provider: "live-provider".to_string(),
            reasoning_effort: None,
            service_tier: None,
        });
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("reconciled row should persist");

        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            codex_home.join("rollout.jsonl"),
            metadata.created_at,
            SessionSource::Cli,
        );
        builder.model_provider = Some("session-provider".to_string());
        builder.cwd = codex_home.clone();
        // A live flush re-applies the rollout's older run config alongside a
        // newer turn context. It must not roll the repaired column back.
        let items = vec![
            RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(
                protocol::protocol::ThreadRunConfigUpdatedEvent {
                    run_config: ThreadRunConfig {
                        model: "stale-model".to_string(),
                        model_provider: "stale-provider".to_string(),
                        reasoning_effort: None,
                        service_tier: None,
                    },
                },
            )),
            RolloutItem::TurnContext(protocol::protocol::TurnContextItem {
                turn_id: None,
                trace_id: None,
                cwd: codex_home.clone(),
                current_date: None,
                timezone: None,
                approval_policy: protocol::protocol::AskForApproval::Never,
                sandbox_policy: protocol::protocol::SandboxPolicy::new_read_only_policy(),
                permission_profile: None,
                network: None,
                file_system_sandbox_policy: None,
                model: "live-model".to_string(),
                personality: None,
                collaboration_mode: None,
                effort: None,
                summary: protocol::config_types::ReasoningSummary::Auto,
                user_instructions: None,
                developer_instructions: None,
                init_context_snapshot: None,
                final_output_json_schema: None,
                truncation_policy: None,
            }),
        ];

        runtime
            .apply_rollout_items(
                &builder, &items, /*new_thread_memory_mode*/ None,
                /*updated_at_override*/ None,
            )
            .await
            .expect("rollout items should apply");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(
            persisted
                .run_config
                .as_ref()
                .map(|run_config| run_config.model.as_str()),
            Some("live-model"),
            "a live flush must not roll back the reconciled run config"
        );
        assert_eq!(persisted.model.as_deref(), Some("live-model"));
    }

    #[tokio::test]
    async fn upsert_thread_preserves_existing_preview_when_incoming_preview_is_empty() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000459").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.first_user_message = None;
        metadata.preview = Some("migrated goal preview".to_string());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let mut rollout_metadata = metadata.clone();
        rollout_metadata.preview = None;

        runtime
            .upsert_thread(&rollout_metadata)
            .await
            .expect("rollout upsert should succeed");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.preview.as_deref(), Some("migrated goal preview"));
    }

    #[tokio::test]
    async fn update_thread_git_info_preserves_newer_non_git_metadata() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000789").expect("valid thread id");
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let updated_at = datetime_to_epoch_millis(
            DateTime::<Utc>::from_timestamp(1_700_000_100, 0).expect("timestamp"),
        );
        sqlx::query(
            "UPDATE threads SET updated_at = ?, updated_at_ms = ?, tokens_used = ?, first_user_message = ?, preview = ? WHERE id = ?",
        )
        .bind(updated_at / 1000)
        .bind(updated_at)
        .bind(123_i64)
        .bind("newer preview")
        .bind("newer preview")
        .bind(thread_id.to_string())
        .execute(runtime.pool.as_ref())
        .await
        .expect("concurrent metadata write should succeed");

        let updated = runtime
            .update_thread_git_info(
                thread_id,
                Some(Some("abc123")),
                Some(Some("feature/branch")),
                Some(Some("git@example.com:openai/codex.git")),
            )
            .await
            .expect("git info update should succeed");
        assert!(updated, "git info update should touch the thread row");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.tokens_used, 123);
        assert_eq!(
            persisted.first_user_message.as_deref(),
            Some("newer preview")
        );
        assert_eq!(persisted.preview.as_deref(), Some("newer preview"));
        assert_eq!(datetime_to_epoch_millis(persisted.updated_at), updated_at);
        assert_eq!(persisted.git_sha.as_deref(), Some("abc123"));
        assert_eq!(persisted.git_branch.as_deref(), Some("feature/branch"));
        assert_eq!(
            persisted.git_origin_url.as_deref(),
            Some("git@example.com:openai/codex.git")
        );
    }

    #[tokio::test]
    async fn insert_thread_if_absent_preserves_existing_metadata() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000791").expect("valid thread id");

        let mut existing = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        existing.tokens_used = 123;
        existing.first_user_message = Some("newer preview".to_string());
        existing.preview = Some("newer preview".to_string());
        existing.updated_at = DateTime::<Utc>::from_timestamp(1_700_000_100, 0).expect("timestamp");
        runtime
            .upsert_thread(&existing)
            .await
            .expect("initial upsert should succeed");

        let mut fallback = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        fallback.tokens_used = 0;
        fallback.first_user_message = None;
        fallback.preview = None;
        fallback.updated_at = DateTime::<Utc>::from_timestamp(1_700_000_000, 0).expect("timestamp");

        let inserted = runtime
            .insert_thread_if_absent(&fallback)
            .await
            .expect("insert should succeed");
        assert!(!inserted, "existing rows should not be overwritten");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.tokens_used, 123);
        assert_eq!(
            persisted.first_user_message.as_deref(),
            Some("newer preview")
        );
        assert_eq!(persisted.preview.as_deref(), Some("newer preview"));
        assert_eq!(
            datetime_to_epoch_millis(persisted.updated_at),
            datetime_to_epoch_millis(existing.updated_at)
        );
    }

    #[tokio::test]
    async fn update_thread_git_info_can_clear_fields() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000790").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.git_sha = Some("abc123".to_string());
        metadata.git_branch = Some("feature/branch".to_string());
        metadata.git_origin_url = Some("git@example.com:openai/codex.git".to_string());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let updated = runtime
            .update_thread_git_info(thread_id, Some(None), Some(None), Some(None))
            .await
            .expect("git info clear should succeed");
        assert!(updated, "git info clear should touch the thread row");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.git_sha, None);
        assert_eq!(persisted.git_branch, None);
        assert_eq!(persisted.git_origin_url, None);
    }

    #[tokio::test]
    async fn touch_thread_updated_at_updates_only_updated_at() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000791").expect("valid thread id");
        let mut metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        metadata.title = "original title".to_string();
        metadata.first_user_message = Some("first-user-message".to_string());
        metadata.preview = None;

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let touched_at = DateTime::<Utc>::from_timestamp(1_700_001_111, 0).expect("timestamp");
        let touched = runtime
            .touch_thread_updated_at(thread_id, touched_at)
            .await
            .expect("touch should succeed");
        assert!(touched);

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.updated_at, touched_at);
        assert_eq!(persisted.title, "original title");
        assert_eq!(
            persisted.first_user_message.as_deref(),
            Some("first-user-message")
        );
        assert_eq!(persisted.preview.as_deref(), Some("first-user-message"));
    }

    #[tokio::test]
    async fn thread_updated_at_uses_unique_epoch_millis_and_reads_legacy_seconds() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let first_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000901").expect("valid thread id");
        let second_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000902").expect("valid thread id");
        let older_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000903").expect("valid thread id");
        let updated_at =
            DateTime::<Utc>::from_timestamp_millis(1_700_001_111_123).expect("timestamp millis");
        let mut first = test_thread_metadata(&codex_home, first_id, codex_home.clone());
        first.updated_at = updated_at;
        let mut second = test_thread_metadata(&codex_home, second_id, codex_home.clone());
        second.updated_at = updated_at;

        runtime
            .upsert_thread(&first)
            .await
            .expect("first upsert should succeed");
        runtime
            .upsert_thread(&second)
            .await
            .expect("second upsert should succeed");

        let first = runtime
            .get_thread(first_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        let second = runtime
            .get_thread(second_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(
            datetime_to_epoch_millis(first.updated_at),
            1_700_001_111_123
        );
        assert_eq!(
            datetime_to_epoch_millis(second.updated_at),
            1_700_001_111_124
        );
        let second_row: (i64, i64, Option<i64>, Option<i64>) = sqlx::query_as(
            "SELECT created_at, updated_at, created_at_ms, updated_at_ms FROM threads WHERE id = ?",
        )
        .bind(second_id.to_string())
        .fetch_one(runtime.pool.as_ref())
        .await
        .expect("thread timestamp row should load");
        assert_eq!(
            second_row,
            (
                datetime_to_epoch_seconds(second.created_at),
                1_700_001_111,
                Some(datetime_to_epoch_millis(second.created_at)),
                Some(1_700_001_111_124)
            )
        );

        let older_updated_at =
            DateTime::<Utc>::from_timestamp_millis(1_700_001_100_123).expect("timestamp millis");
        let mut older = test_thread_metadata(&codex_home, older_id, codex_home.clone());
        older.updated_at = older_updated_at;
        runtime
            .upsert_thread(&older)
            .await
            .expect("older upsert should succeed");
        let older = runtime
            .get_thread(older_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(
            datetime_to_epoch_millis(older.updated_at),
            1_700_001_100_123
        );

        sqlx::query("UPDATE threads SET updated_at = ? WHERE id = ?")
            .bind(1_700_001_112_i64)
            .bind(first_id.to_string())
            .execute(runtime.pool.as_ref())
            .await
            .expect("legacy timestamp write should succeed");
        let legacy = runtime
            .get_thread(first_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(
            datetime_to_epoch_millis(legacy.updated_at),
            1_700_001_112_000
        );
    }

    #[tokio::test]
    async fn apply_rollout_items_uses_override_updated_at_when_provided() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id =
            ThreadId::from_string("00000000-0000-0000-0000-000000000792").expect("valid thread id");
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());

        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let builder = ThreadMetadataBuilder::new(
            thread_id,
            metadata.rollout_path.clone(),
            metadata.created_at,
            SessionSource::Cli,
        );
        let items = vec![RolloutItem::EventMsg(EventMsg::TokenCount(
            protocol::protocol::TokenCountEvent {
                cache_usage: None,
                info: Some(protocol::protocol::TokenUsageInfo {
                    total_token_usage: protocol::protocol::TokenUsage {
                        input_tokens: 0,
                        cached_input_tokens: 0,
                        output_tokens: 0,
                        reasoning_output_tokens: 0,
                        total_tokens: 321,
                    },
                    last_token_usage: protocol::protocol::TokenUsage::default(),
                    model_context_window: None,
                }),
                rate_limits: None,
            },
        ))];
        let override_updated_at =
            DateTime::<Utc>::from_timestamp(1_700_001_234, 0).expect("timestamp");

        runtime
            .apply_rollout_items(
                &builder,
                &items,
                /*new_thread_memory_mode*/ None,
                Some(override_updated_at),
            )
            .await
            .expect("apply_rollout_items should succeed");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.tokens_used, 321);
        assert_eq!(persisted.updated_at, override_updated_at);
    }

    #[tokio::test]
    async fn mark_archived_and_unarchived_do_not_clobber_concurrent_metadata() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        // A concurrent metadata write lands between the archive read and write.
        sqlx::query("UPDATE threads SET title = ?, preview = ? WHERE id = ?")
            .bind("concurrent title")
            .bind("concurrent preview")
            .bind(thread_id.to_string())
            .execute(runtime.pool.as_ref())
            .await
            .expect("concurrent metadata write should succeed");

        let archived_path = codex_home.join("archived_sessions/rollout.jsonl");
        runtime
            .mark_archived(thread_id, archived_path.as_path(), Utc::now())
            .await
            .expect("mark archived should succeed");
        let archived = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(archived.title, "concurrent title");
        assert_eq!(archived.preview.as_deref(), Some("concurrent preview"));
        assert_eq!(archived.rollout_path, archived_path);
        assert!(archived.archived_at.is_some());

        let restored_path = codex_home.join("sessions/rollout.jsonl");
        runtime
            .mark_unarchived(thread_id, restored_path.as_path())
            .await
            .expect("mark unarchived should succeed");
        let restored = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(restored.title, "concurrent title");
        assert_eq!(restored.preview.as_deref(), Some("concurrent preview"));
        assert_eq!(restored.rollout_path, restored_path);
        assert!(restored.archived_at.is_none());
    }

    #[tokio::test]
    async fn mark_archived_missing_thread_is_a_noop() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let path = codex_home.join("archived_sessions/rollout.jsonl");
        runtime
            .mark_archived(thread_id, path.as_path(), Utc::now())
            .await
            .expect("missing thread archive should be a no-op");
        runtime
            .mark_unarchived(thread_id, path.as_path())
            .await
            .expect("missing thread unarchive should be a no-op");
        assert!(runtime.get_thread(thread_id).await.expect("load").is_none());
    }

    #[tokio::test]
    async fn apply_rollout_items_commits_metadata_and_followups_together() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let builder = ThreadMetadataBuilder::new(
            thread_id,
            metadata.rollout_path.clone(),
            metadata.created_at,
            SessionSource::Cli,
        );
        let items = vec![
            RolloutItem::SessionMeta(SessionMetaLine {
                meta: SessionMeta {
                    id: thread_id,
                    forked_from_id: None,
                    timestamp: metadata.created_at.to_rfc3339(),
                    cwd: PathBuf::new(),
                    originator: String::new(),
                    cli_version: String::new(),
                    source: SessionSource::Cli,
                    thread_source: None,
                    root_thread_mode: None,
                    agent_nickname: None,
                    agent_role: None,
                    model_provider: None,
                    base_instructions: None,
                    dynamic_tools: Some(vec![dynamic_tool(0, None)]),
                    subscriptions: None,
                    memory_mode: Some("polluted".to_string()),
                },
                git: None,
            }),
            RolloutItem::EventMsg(EventMsg::ThreadSkillsUpdated(
                protocol::protocol::ThreadSkillsUpdatedEvent {
                    skills: vec![thread_skill(0)],
                },
            )),
        ];
        runtime
            .apply_rollout_items(
                &builder,
                &items,
                /*new_thread_memory_mode*/ None,
                /*updated_at_override*/ None,
            )
            .await
            .expect("apply_rollout_items should succeed");

        let persisted = runtime
            .get_thread(thread_id)
            .await
            .expect("thread should load")
            .expect("thread should exist");
        assert_eq!(persisted.title, metadata.title);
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
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("skills should load")
                .map(|skills| skills.len()),
            Some(1)
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_atomic_if_skips_missing_and_unchanged_rows() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let missing = runtime
            .update_thread_metadata_atomic_if(thread_id, Box::new(|existing| existing))
            .await
            .expect("missing atomic update should succeed");
        assert_eq!(missing, state_api::ThreadMetadataAtomicWrite::Missing);

        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");
        let unchanged = runtime
            .update_thread_metadata_atomic_if(thread_id, Box::new(|existing| {
                let metadata = existing.expect("thread should exist");
                assert_eq!(metadata.title, "");
                None
            }))
            .await
            .expect("unchanged atomic update should succeed");
        assert_eq!(unchanged, state_api::ThreadMetadataAtomicWrite::Unchanged);

        let written = runtime
            .update_thread_metadata_atomic_if(thread_id, Box::new(|existing| {
                let mut metadata = existing.expect("thread should exist");
                metadata.title = "atomic title".to_string();
                Some(metadata)
            }))
            .await
            .expect("written atomic update should succeed");
        assert_eq!(written, state_api::ThreadMetadataAtomicWrite::Written);
        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("thread should load")
                .expect("thread should exist")
                .title,
            "atomic title"
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_atomic_if_with_memory_mode_writes_both_facts() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");
        assert_eq!(
            runtime
                .get_thread_memory_mode(thread_id)
                .await
                .expect("memory mode should load"),
            Some("enabled".to_string())
        );

        let written = runtime
            .update_thread_metadata_atomic_if_with_memory_mode(
                thread_id,
                Box::new(|existing| {
                    let mut metadata = existing.expect("thread should exist");
                    metadata.title = "atomic title".to_string();
                    Some(metadata)
                }),
                "disabled",
            )
            .await
            .expect("atomic update should succeed");
        assert_eq!(written, state_api::ThreadMetadataAtomicWrite::Written);
        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("thread should load")
                .expect("thread should exist")
                .title,
            "atomic title"
        );
        assert_eq!(
            runtime
                .get_thread_memory_mode(thread_id)
                .await
                .expect("memory mode should load"),
            Some("disabled".to_string())
        );

        // A `None` update skips the write entirely, matching
        // `update_thread_metadata_atomic_if`; the row and mode stay untouched.
        let unchanged = runtime
            .update_thread_metadata_atomic_if_with_memory_mode(
                thread_id,
                Box::new(|existing| {
                    existing.expect("thread should exist");
                    None
                }),
                "enabled",
            )
            .await
            .expect("atomic update should succeed");
        assert_eq!(unchanged, state_api::ThreadMetadataAtomicWrite::Unchanged);
        assert_eq!(
            runtime
                .get_thread_memory_mode(thread_id)
                .await
                .expect("memory mode should load"),
            Some("disabled".to_string())
        );
    }

    #[tokio::test]
    async fn update_thread_metadata_atomic_with_followups_writes_all_rows_together() {
        let codex_home = unique_temp_dir();
        let runtime = StateRuntime::init(codex_home.clone(), "test-provider".to_string())
            .await
            .expect("state db should initialize");
        let thread_id = ThreadId::new();
        let metadata = test_thread_metadata(&codex_home, thread_id, codex_home.clone());
        runtime
            .upsert_thread(&metadata)
            .await
            .expect("initial upsert should succeed");

        let tools = vec![dynamic_tool(0, None), dynamic_tool(1, None)];
        let skills = vec![thread_skill(0)];
        runtime
            .update_thread_metadata_atomic_with_followups(
                thread_id,
                Box::new(|existing| {
                    let mut metadata = existing.expect("thread should exist");
                    metadata.title = "followups title".to_string();
                    metadata
                }),
                Some("disabled"),
                Some(tools.as_slice()),
                Some(skills.as_slice()),
            )
            .await
            .expect("atomic followups update should succeed");

        assert_eq!(
            runtime
                .get_thread(thread_id)
                .await
                .expect("thread should load")
                .expect("thread should exist")
                .title,
            "followups title"
        );
        assert_eq!(
            runtime
                .get_thread_memory_mode(thread_id)
                .await
                .expect("memory mode should load"),
            Some("disabled".to_string())
        );
        assert_eq!(
            runtime
                .get_dynamic_tools(thread_id)
                .await
                .expect("dynamic tools should load"),
            Some(tools.clone())
        );
        assert_eq!(
            runtime
                .get_thread_skills(thread_id)
                .await
                .expect("skills should load"),
            Some(skills)
        );

        // A follow-up failure rolls the metadata upsert back with it. The
        // test-only trigger makes the dynamic-tools insert fail after the
        // metadata upsert already ran inside the same transaction.
        let failing_thread_id = ThreadId::new();
        sqlx::query(
            "CREATE TRIGGER fail_dynamic_tools BEFORE INSERT ON thread_dynamic_tools \
             BEGIN SELECT RAISE(ABORT, 'boom'); END",
        )
        .execute(runtime.pool.as_ref())
        .await
        .expect("test trigger should install");
        let failing = runtime
            .update_thread_metadata_atomic_with_followups(
                failing_thread_id,
                Box::new(|existing| {
                    assert!(existing.is_none(), "thread should not exist yet");
                    metadata_for_thread(&codex_home, failing_thread_id)
                }),
                Some("disabled"),
                Some(tools.as_slice()),
                None,
            )
            .await;
        sqlx::query("DROP TRIGGER fail_dynamic_tools")
            .execute(runtime.pool.as_ref())
            .await
            .expect("test trigger should drop");
        assert!(
            failing.is_err(),
            "dynamic tools failure must fail the transaction"
        );
        assert!(
            runtime
                .get_thread(failing_thread_id)
                .await
                .expect("thread should load")
                .is_none(),
            "a failed follow-up must roll back the metadata upsert"
        );
    }

    fn metadata_for_thread(codex_home: &std::path::Path, thread_id: ThreadId) -> crate::ThreadMetadata {
        let mut builder = ThreadMetadataBuilder::new(
            thread_id,
            codex_home.join("rollout.jsonl"),
            Utc::now(),
            SessionSource::Cli,
        );
        builder.model_provider = Some("test-provider".to_string());
        builder.cwd = codex_home.to_path_buf();
        builder.build("test-provider")
    }


}
