use super::*;
use protocol::protocol::SessionSource;
use state_api::AgentDeletionState;
use state_api::ThreadSpawnEdgeAdmission;

impl StateRuntime {
    /// Persist or replace the directional parent-child edge for a spawned thread.
    pub async fn upsert_thread_spawn_edge(
        &self,
        parent_thread_id: ThreadId,
        child_thread_id: ThreadId,
        status: crate::DirectionalThreadSpawnEdgeStatus,
    ) -> anyhow::Result<ThreadSpawnEdgeAdmission> {
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        if status == crate::DirectionalThreadSpawnEdgeStatus::Open {
            let child_unavailable = sqlx::query_scalar::<_, i64>(
                "SELECT 1 FROM agent_deletion_states WHERE thread_id = ? LIMIT 1",
            )
            .bind(child_thread_id.to_string())
            .fetch_optional(&mut *transaction)
            .await?
            .is_some();
            if child_unavailable {
                transaction.rollback().await?;
                return Ok(ThreadSpawnEdgeAdmission::ChildUnavailable);
            }
            let parent_or_ancestor_unavailable = sqlx::query_scalar::<_, i64>(
                r#"
WITH RECURSIVE ancestors(thread_id) AS (
    SELECT ?
    UNION
    SELECT edges.parent_thread_id
    FROM thread_spawn_edges AS edges
    JOIN ancestors ON edges.child_thread_id = ancestors.thread_id
)
SELECT 1
FROM agent_deletion_states
JOIN ancestors ON ancestors.thread_id = agent_deletion_states.thread_id
LIMIT 1
                "#,
            )
            .bind(parent_thread_id.to_string())
            .fetch_optional(&mut *transaction)
            .await?
            .is_some();
            if parent_or_ancestor_unavailable {
                sqlx::query(
                    r#"
INSERT INTO agent_deletion_states (thread_id, state, updated_at_ms)
VALUES (?, ?, ?)
ON CONFLICT(thread_id) DO NOTHING
                    "#,
                )
                .bind(child_thread_id.to_string())
                .bind(AgentDeletionState::Blocked.as_ref())
                .bind(Utc::now().timestamp_millis())
                .execute(&mut *transaction)
                .await?;
                transaction.commit().await?;
                return Ok(ThreadSpawnEdgeAdmission::ParentUnavailable);
            }
        }
        sqlx::query(
            r#"
INSERT INTO thread_spawn_edges (
    parent_thread_id,
    child_thread_id,
    status
) VALUES (?, ?, ?)
ON CONFLICT(child_thread_id) DO UPDATE SET
    parent_thread_id = CASE
        WHEN thread_spawn_edges.status = 'closed' AND excluded.status = 'open'
        THEN thread_spawn_edges.parent_thread_id
        ELSE excluded.parent_thread_id
    END,
    status = CASE
        WHEN thread_spawn_edges.status = 'closed' AND excluded.status = 'open'
        THEN thread_spawn_edges.status
        ELSE excluded.status
    END
            "#,
        )
        .bind(parent_thread_id.to_string())
        .bind(child_thread_id.to_string())
        .bind(status.as_ref())
        .execute(&mut *transaction)
        .await?;
        transaction.commit().await?;
        Ok(ThreadSpawnEdgeAdmission::Persisted)
    }

    /// Update the persisted lifecycle status of a spawned thread's incoming edge.
    pub async fn set_thread_spawn_edge_status(
        &self,
        child_thread_id: ThreadId,
        status: crate::DirectionalThreadSpawnEdgeStatus,
    ) -> anyhow::Result<()> {
        sqlx::query("UPDATE thread_spawn_edges SET status = ? WHERE child_thread_id = ?")
            .bind(status.as_ref())
            .bind(child_thread_id.to_string())
            .execute(self.pool.as_ref())
            .await?;
        Ok(())
    }

    pub async fn transition_thread_spawn_edge_status(
        &self,
        child_thread_id: ThreadId,
        expected: crate::DirectionalThreadSpawnEdgeStatus,
        next: crate::DirectionalThreadSpawnEdgeStatus,
    ) -> anyhow::Result<bool> {
        let result = sqlx::query(
            "UPDATE thread_spawn_edges SET status = ? WHERE child_thread_id = ? AND status = ?",
        )
        .bind(next.as_ref())
        .bind(child_thread_id.to_string())
        .bind(expected.as_ref())
        .execute(self.pool.as_ref())
        .await?;
        Ok(result.rows_affected() == 1)
    }

    /// List direct spawned children of `parent_thread_id` whose edge matches `status`.
    pub async fn list_thread_spawn_children_with_status(
        &self,
        parent_thread_id: ThreadId,
        status: crate::DirectionalThreadSpawnEdgeStatus,
    ) -> anyhow::Result<Vec<ThreadId>> {
        self.list_thread_spawn_children_matching(parent_thread_id, Some(status))
            .await
    }

    /// List all direct spawned children of `parent_thread_id`.
    pub async fn list_thread_spawn_children(
        &self,
        parent_thread_id: ThreadId,
    ) -> anyhow::Result<Vec<ThreadId>> {
        self.list_thread_spawn_children_matching(parent_thread_id, /*status*/ None)
            .await
    }

    /// List spawned descendants of `root_thread_id` whose edges match `status`.
    ///
    /// Descendants are returned breadth-first by depth, then by thread id for stable ordering.
    pub async fn list_thread_spawn_descendants_with_status(
        &self,
        root_thread_id: ThreadId,
        status: crate::DirectionalThreadSpawnEdgeStatus,
    ) -> anyhow::Result<Vec<ThreadId>> {
        self.list_thread_spawn_descendants_matching(root_thread_id, Some(status))
            .await
    }

    /// List all spawned descendants of `root_thread_id`.
    ///
    /// Descendants are returned breadth-first by depth, then by thread id for stable ordering.
    pub async fn list_thread_spawn_descendants(
        &self,
        root_thread_id: ThreadId,
    ) -> anyhow::Result<Vec<ThreadId>> {
        self.list_thread_spawn_descendants_matching(root_thread_id, /*status*/ None)
            .await
    }

    /// Find the root ancestor for a thread-spawn child, if the thread is in a persisted spawn tree.
    pub async fn find_thread_spawn_root(
        &self,
        child_thread_id: ThreadId,
    ) -> anyhow::Result<Option<ThreadId>> {
        let rows = sqlx::query(
            r#"
WITH RECURSIVE ancestors(parent_thread_id, child_thread_id, depth, path) AS (
    SELECT parent_thread_id, child_thread_id, 1, printf(',%s,%s,', parent_thread_id, child_thread_id)
    FROM thread_spawn_edges
    WHERE child_thread_id = ?
    UNION ALL
    SELECT edge.parent_thread_id,
           edge.child_thread_id,
           ancestors.depth + 1,
           ancestors.path || edge.parent_thread_id || ','
    FROM thread_spawn_edges AS edge
    JOIN ancestors ON edge.child_thread_id = ancestors.parent_thread_id
    WHERE instr(ancestors.path, ',' || edge.parent_thread_id || ',') = 0
)
SELECT parent_thread_id
FROM ancestors
ORDER BY depth DESC
LIMIT 1
            "#,
        )
        .bind(child_thread_id.to_string())
        .fetch_all(self.pool.as_ref())
        .await?;
        let Some(row) = rows.into_iter().next() else {
            return Ok(None);
        };
        Ok(Some(ThreadId::try_from(
            row.try_get::<String, _>("parent_thread_id")?,
        )?))
    }

    /// Find the direct persisted parent for a spawned thread.
    pub async fn find_thread_spawn_parent(
        &self,
        child_thread_id: ThreadId,
    ) -> anyhow::Result<Option<ThreadId>> {
        let row = sqlx::query(
            "SELECT parent_thread_id FROM thread_spawn_edges WHERE child_thread_id = ?",
        )
        .bind(child_thread_id.to_string())
        .fetch_optional(self.pool.as_ref())
        .await?;
        row.map(|row| {
            ThreadId::try_from(row.try_get::<String, _>("parent_thread_id")?)
                .map_err(anyhow::Error::from)
        })
        .transpose()
    }

    async fn list_thread_spawn_children_matching(
        &self,
        parent_thread_id: ThreadId,
        status: Option<crate::DirectionalThreadSpawnEdgeStatus>,
    ) -> anyhow::Result<Vec<ThreadId>> {
        let mut query = String::from(
            "SELECT child_thread_id FROM thread_spawn_edges WHERE parent_thread_id = ?",
        );
        if status.is_some() {
            query.push_str(" AND status = ?");
        }
        query.push_str(" ORDER BY child_thread_id");

        let mut sql = sqlx::query(query.as_str()).bind(parent_thread_id.to_string());
        if let Some(status) = status {
            sql = sql.bind(status.to_string());
        }

        let rows = sql.fetch_all(self.pool.as_ref()).await?;
        rows.into_iter()
            .map(|row| {
                ThreadId::try_from(row.try_get::<String, _>("child_thread_id")?).map_err(Into::into)
            })
            .collect()
    }

    async fn list_thread_spawn_descendants_matching(
        &self,
        root_thread_id: ThreadId,
        status: Option<crate::DirectionalThreadSpawnEdgeStatus>,
    ) -> anyhow::Result<Vec<ThreadId>> {
        let status_filter = if status.is_some() {
            " AND status = ?"
        } else {
            ""
        };
        let query = format!(
            r#"
WITH RECURSIVE subtree(child_thread_id, depth) AS (
    SELECT child_thread_id, 1
    FROM thread_spawn_edges
    WHERE parent_thread_id = ?{status_filter}
    UNION ALL
    SELECT edge.child_thread_id, subtree.depth + 1
    FROM thread_spawn_edges AS edge
    JOIN subtree ON edge.parent_thread_id = subtree.child_thread_id
    WHERE 1 = 1{status_filter}
)
SELECT child_thread_id
FROM subtree
ORDER BY depth ASC, child_thread_id ASC
            "#
        );

        let mut sql = sqlx::query(query.as_str()).bind(root_thread_id.to_string());
        if let Some(status) = status {
            let status = status.to_string();
            sql = sql.bind(status.clone()).bind(status);
        }

        let rows = sql.fetch_all(self.pool.as_ref()).await?;
        rows.into_iter()
            .map(|row| {
                ThreadId::try_from(row.try_get::<String, _>("child_thread_id")?).map_err(Into::into)
            })
            .collect()
    }

    async fn insert_thread_spawn_edge_if_absent(
        &self,
        parent_thread_id: ThreadId,
        child_thread_id: ThreadId,
    ) -> anyhow::Result<()> {
        sqlx::query(
            r#"
INSERT INTO thread_spawn_edges (
    parent_thread_id,
    child_thread_id,
    status
) VALUES (?, ?, ?)
ON CONFLICT(child_thread_id) DO NOTHING
            "#,
        )
        .bind(parent_thread_id.to_string())
        .bind(child_thread_id.to_string())
        .bind(crate::DirectionalThreadSpawnEdgeStatus::Open.as_ref())
        .execute(self.pool.as_ref())
        .await?;
        Ok(())
    }

    pub(super) async fn insert_thread_spawn_edge_from_source_if_absent(
        &self,
        child_thread_id: ThreadId,
        source: &str,
    ) -> anyhow::Result<()> {
        let Some(parent_thread_id) = thread_spawn_parent_thread_id_from_source_str(source) else {
            return Ok(());
        };
        self.insert_thread_spawn_edge_if_absent(parent_thread_id, child_thread_id)
            .await
    }
}

fn thread_spawn_parent_thread_id_from_source_str(source: &str) -> Option<ThreadId> {
    let parsed_source = serde_json::from_str(source)
        .or_else(|_| serde_json::from_value::<SessionSource>(Value::String(source.to_string())));
    match parsed_source.ok() {
        Some(SessionSource::SubAgent(protocol::protocol::SubAgentSource::ThreadSpawn {
            parent_thread_id,
            ..
        })) => Some(parent_thread_id),
        _ => None,
    }
}
