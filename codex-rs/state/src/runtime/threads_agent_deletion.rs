use super::*;

impl StateRuntime {
    pub async fn get_agent_deletion_state(
        &self,
        thread_id: ThreadId,
    ) -> anyhow::Result<Option<AgentDeletionState>> {
        let state = sqlx::query_scalar::<_, String>(
            "SELECT state FROM agent_deletion_states WHERE thread_id = ?",
        )
        .bind(thread_id.to_string())
        .fetch_optional(self.pool.as_ref())
        .await?;
        state
            .map(|state| {
                state
                    .parse::<AgentDeletionState>()
                    .map_err(anyhow::Error::from)
            })
            .transpose()
    }

    pub async fn list_unavailable_agent_ids(&self) -> anyhow::Result<Vec<ThreadId>> {
        let rows = sqlx::query_scalar::<_, String>("SELECT thread_id FROM agent_deletion_states")
            .fetch_all(self.pool.as_ref())
            .await?;
        rows.into_iter()
            .map(|thread_id| ThreadId::try_from(thread_id).map_err(anyhow::Error::from))
            .collect()
    }

    pub async fn begin_agent_subtree_deletion(
        &self,
        thread_ids: &[ThreadId],
    ) -> anyhow::Result<AgentDeletionAdmission> {
        if thread_ids.is_empty() {
            anyhow::bail!("agent deletion subtree must not be empty");
        }
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        let mut existing_states = Vec::new();
        for thread_id in thread_ids {
            if let Some(state) = sqlx::query_scalar::<_, String>(
                "SELECT state FROM agent_deletion_states WHERE thread_id = ?",
            )
            .bind(thread_id.to_string())
            .fetch_optional(&mut *transaction)
            .await?
            {
                existing_states.push((*thread_id, state));
            }
        }
        if existing_states.len() == thread_ids.len()
            && existing_states
                .iter()
                .all(|(_, state)| state == AgentDeletionState::Deleted.as_ref())
        {
            transaction.rollback().await?;
            return Ok(AgentDeletionAdmission::AlreadyDeleted);
        }
        if !existing_states.is_empty() {
            transaction.rollback().await?;
            return Ok(AgentDeletionAdmission::Conflict);
        }
        let thread_ids = thread_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let updated_at_ms = Utc::now().timestamp_millis();
        for chunk in thread_ids.chunks(AGENT_DELETION_ADMISSION_INSERT_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new(
                "INSERT INTO agent_deletion_states (thread_id, state, updated_at_ms) ",
            );
            builder.push_values(chunk, |mut row, thread_id| {
                row.push_bind(thread_id.as_str())
                    .push_bind(AgentDeletionState::Deleting.as_ref())
                    .push_bind(updated_at_ms);
            });
            builder.build().execute(&mut *transaction).await?;
        }
        transaction.commit().await?;
        Ok(AgentDeletionAdmission::Started)
    }

    pub async fn extend_agent_subtree_deletion(
        &self,
        claimed_thread_ids: &[ThreadId],
        expanded_thread_ids: &[ThreadId],
    ) -> anyhow::Result<AgentDeletionAdmission> {
        if claimed_thread_ids.is_empty() || expanded_thread_ids.is_empty() {
            anyhow::bail!("agent deletion subtree must not be empty");
        }
        let claimed_thread_ids = claimed_thread_ids.iter().copied().collect::<HashSet<_>>();
        if !claimed_thread_ids
            .iter()
            .all(|thread_id| expanded_thread_ids.contains(thread_id))
        {
            return Ok(AgentDeletionAdmission::Conflict);
        }
        let mut transaction = self.pool.begin_with("BEGIN IMMEDIATE").await?;
        for thread_id in expanded_thread_ids {
            let existing_state = sqlx::query_scalar::<_, String>(
                "SELECT state FROM agent_deletion_states WHERE thread_id = ?",
            )
            .bind(thread_id.to_string())
            .fetch_optional(&mut *transaction)
            .await?;
            if claimed_thread_ids.contains(thread_id) {
                if existing_state.as_deref() != Some(AgentDeletionState::Deleting.as_ref()) {
                    transaction.rollback().await?;
                    return Ok(AgentDeletionAdmission::Conflict);
                }
            } else if existing_state.is_some() {
                transaction.rollback().await?;
                return Ok(AgentDeletionAdmission::Conflict);
            }
        }
        let unclaimed_thread_ids = expanded_thread_ids
            .iter()
            .filter(|thread_id| !claimed_thread_ids.contains(thread_id))
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let updated_at_ms = Utc::now().timestamp_millis();
        for chunk in unclaimed_thread_ids.chunks(AGENT_DELETION_EXTENSION_INSERT_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new(
                "INSERT INTO agent_deletion_states (thread_id, state, updated_at_ms) ",
            );
            builder.push_values(chunk, |mut row, thread_id| {
                row.push_bind(thread_id.as_str())
                    .push_bind(AgentDeletionState::Deleting.as_ref())
                    .push_bind(updated_at_ms);
            });
            builder.build().execute(&mut *transaction).await?;
        }
        transaction.commit().await?;
        Ok(AgentDeletionAdmission::Started)
    }

    pub async fn set_agent_subtree_deletion_state(
        &self,
        thread_ids: &[ThreadId],
        state: AgentDeletionState,
    ) -> anyhow::Result<()> {
        let thread_ids = thread_ids
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        let mut transaction = self.pool.begin().await?;
        let updated_at_ms = Utc::now().timestamp_millis();
        for chunk in thread_ids.chunks(AGENT_DELETION_STATES_UPSERT_CHUNK_SIZE) {
            let mut builder = QueryBuilder::<Sqlite>::new(
                r#"
INSERT INTO agent_deletion_states (thread_id, state, updated_at_ms)
                "#,
            );
            builder.push_values(chunk, |mut row, thread_id| {
                row.push_bind(thread_id.as_str())
                    .push_bind(state.as_ref())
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
        Ok(())
    }

    pub async fn clear_agent_subtree_deletion(
        &self,
        thread_ids: &[ThreadId],
    ) -> anyhow::Result<()> {
        let mut transaction = self.pool.begin().await?;
        for thread_id in thread_ids {
            sqlx::query("DELETE FROM agent_deletion_states WHERE thread_id = ?")
                .bind(thread_id.to_string())
                .execute(&mut *transaction)
                .await?;
        }
        transaction.commit().await?;
        Ok(())
    }
}
