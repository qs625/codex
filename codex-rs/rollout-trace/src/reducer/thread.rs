//! Thread and turn reduction.
//!
//! Threads are the container that every other reducer module links into. This
//! module owns the identity metadata parsing as well, so the central dispatcher
//! does not need to know the shape of multi-agent session-source payloads.

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use serde::Deserialize;
use serde_json::Value;

use super::TraceReducer;
use super::tool::spawn_edge_id;
use crate::model::AgentOrigin;
use crate::model::AgentThread;
use crate::model::TraceTurn;
use crate::model::TurnId;
use crate::model::ExecutionStatus;
use crate::model::ExecutionWindow;
use crate::model::RolloutStatus;
use crate::payload::RawPayloadRef;
use crate::raw_event::RawEventSeq;

impl TraceReducer {
    /// Inserts a thread and derives its multi-agent identity from optional metadata.
    ///
    /// The raw event carries a denormalized agent path; when v2 subagent metadata is
    /// present, that metadata is authoritative because it also drives spawn edges and task names.
    pub(super) fn start_thread(
        &mut self,
        seq: RawEventSeq,
        wall_time_unix_ms: i64,
        thread_id: String,
        agent_path: String,
        metadata_payload: Option<RawPayloadRef>,
    ) -> Result<()> {
        if self.rollout.threads.contains_key(&thread_id) {
            bail!("duplicate thread start for {thread_id}");
        }

        let metadata = metadata_payload
            .as_ref()
            .map(|payload| self.thread_started_metadata(payload))
            .transpose()?;
        let spawn = metadata
            .as_ref()
            .and_then(ThreadStartedMetadata::thread_spawn);
        // The v2 SessionSource is the authoritative child identity record.
        // Prefer its nested agent_path over the denormalized event field so
        // task derivation and the spawn edge are based on the same metadata.
        let agent_path = spawn
            .as_ref()
            .and_then(|spawn| spawn.agent_path.clone())
            .or_else(|| {
                metadata
                    .as_ref()
                    .and_then(|metadata| metadata.agent_path.clone())
            })
            .unwrap_or(agent_path);
        let nickname = metadata
            .as_ref()
            .and_then(|metadata| metadata.nickname.clone());
        let default_model = metadata
            .as_ref()
            .and_then(|metadata| metadata.model.clone());
        let origin = if let Some(spawn) = spawn {
            let edge_id = spawn_edge_id(&spawn.parent_thread_id, &thread_id);
            let task_name = spawn
                .task_name
                .clone()
                .unwrap_or_else(|| task_name_from_agent_path(&agent_path));
            let agent_role = spawn.agent_role.clone().unwrap_or_default();

            AgentOrigin::Spawned {
                parent_thread_id: spawn.parent_thread_id,
                spawn_edge_id: edge_id,
                task_name,
                agent_role,
            }
        } else {
            AgentOrigin::Root
        };

        self.rollout.threads.insert(
            thread_id.clone(),
            AgentThread {
                thread_id,
                agent_path,
                nickname,
                origin,
                execution: ExecutionWindow {
                    started_at_unix_ms: wall_time_unix_ms,
                    started_seq: seq,
                    ended_at_unix_ms: None,
                    ended_seq: None,
                    status: ExecutionStatus::Running,
                },
                default_model,
                conversation_item_ids: Vec::new(),
            },
        );
        Ok(())
    }

    /// Marks a thread terminal without treating child shutdown as rollout completion.
    pub(super) fn end_thread(
        &mut self,
        seq: RawEventSeq,
        wall_time_unix_ms: i64,
        thread_id: String,
        status: RolloutStatus,
    ) -> Result<()> {
        let thread = self.thread_mut(&thread_id)?;
        if thread.execution.status != ExecutionStatus::Running {
            bail!(
                "duplicate thread end for {thread_id}: thread is already {:?}",
                thread.execution.status
            );
        }
        thread.execution.ended_at_unix_ms = Some(wall_time_unix_ms);
        thread.execution.ended_seq = Some(seq);
        thread.execution.status = execution_status_for_rollout_status(&status);
        Ok(())
    }

    /// Starts a Codex turn inside an existing thread.
    pub(super) fn start_codex_turn(
        &mut self,
        seq: RawEventSeq,
        wall_time_unix_ms: i64,
        codex_turn_id: TurnId,
        thread_id: String,
    ) -> Result<()> {
        if self.rollout.codex_turns.contains_key(&codex_turn_id) {
            bail!("duplicate codex turn start for {codex_turn_id}");
        }

        self.thread_mut(&thread_id)?;

        self.rollout.codex_turns.insert(
            codex_turn_id.clone(),
            TraceTurn {
                codex_turn_id,
                thread_id,
                execution: ExecutionWindow {
                    started_at_unix_ms: wall_time_unix_ms,
                    started_seq: seq,
                    ended_at_unix_ms: None,
                    ended_seq: None,
                    status: ExecutionStatus::Running,
                },
                input_item_ids: Vec::new(),
            },
        );
        Ok(())
    }

    /// Marks a Codex turn terminal and validates any thread id carried by the raw event.
    pub(super) fn end_codex_turn(
        &mut self,
        seq: RawEventSeq,
        wall_time_unix_ms: i64,
        thread_id: Option<String>,
        codex_turn_id: TurnId,
        status: ExecutionStatus,
    ) -> Result<()> {
        if let Some(event_thread_id) = thread_id.as_deref()
            && let Some(turn) = self.rollout.codex_turns.get(&codex_turn_id)
            && turn.thread_id != event_thread_id
        {
            bail!(
                "codex turn end for {codex_turn_id} used thread {event_thread_id}, \
                 but the turn belongs to {}",
                turn.thread_id
            );
        }

        let Some(turn) = self.rollout.codex_turns.get_mut(&codex_turn_id) else {
            bail!("codex turn end referenced unknown turn {codex_turn_id}");
        };
        if turn.execution.status != ExecutionStatus::Running {
            bail!(
                "duplicate codex turn end for {codex_turn_id}: turn is already {:?}",
                turn.execution.status
            );
        }
        turn.execution.ended_at_unix_ms = Some(wall_time_unix_ms);
        turn.execution.ended_seq = Some(seq);
        turn.execution.status = status.clone();
        self.terminate_running_code_cells_for_turn_end(
            seq,
            wall_time_unix_ms,
            &codex_turn_id,
            &status,
        )?;
        self.close_running_inference_calls_for_turn_end(
            seq,
            wall_time_unix_ms,
            &codex_turn_id,
            &status,
        );
        Ok(())
    }

    /// Converges a terminal rollout end onto any thread, turn, inference call,
    /// or code cell that is still `Running`.
    ///
    /// A trace can stop before a child thread or an in-flight turn records its
    /// own end event. Leaving those objects `Running` would make a finished
    /// rollout look live forever, so the rollout-level terminal status is the
    /// last authoritative close for whatever is still open.
    pub(super) fn finish_rollout(
        &mut self,
        seq: RawEventSeq,
        wall_time_unix_ms: i64,
        status: RolloutStatus,
    ) -> Result<()> {
        self.rollout.status = status.clone();
        self.rollout.ended_at_unix_ms = Some(wall_time_unix_ms);
        if status == RolloutStatus::Running {
            return Ok(());
        }
        let execution_status = execution_status_for_rollout_status(&status);

        let running_turns: Vec<TurnId> = self
            .rollout
            .codex_turns
            .iter()
            .filter(|(_, turn)| turn.execution.status == ExecutionStatus::Running)
            .map(|(turn_id, _)| turn_id.clone())
            .collect();
        for codex_turn_id in running_turns {
            let thread_id = self
                .rollout
                .codex_turns
                .get(&codex_turn_id)
                .map(|turn| turn.thread_id.clone());
            self.end_codex_turn(
                seq,
                wall_time_unix_ms,
                thread_id.as_deref(),
                codex_turn_id,
                execution_status.clone(),
            )?;
        }

        for thread in self.rollout.threads.values_mut() {
            if thread.execution.status == ExecutionStatus::Running {
                thread.execution.ended_at_unix_ms = Some(wall_time_unix_ms);
                thread.execution.ended_seq = Some(seq);
                thread.execution.status = execution_status.clone();
            }
        }
        Ok(())
    }

    /// Returns a mutable thread or reports a reducer error tied to the unknown id.
    pub(super) fn thread_mut(&mut self, thread_id: &str) -> Result<&mut AgentThread> {
        self.rollout
            .threads
            .get_mut(thread_id)
            .with_context(|| format!("trace event referenced unknown thread {thread_id}"))
    }

    fn thread_started_metadata(
        &self,
        metadata_payload: &RawPayloadRef,
    ) -> Result<ThreadStartedMetadata> {
        let value = self.read_payload_json(metadata_payload)?;
        serde_json::from_value(value)
            .with_context(|| format!("parse thread metadata {}", metadata_payload.raw_payload_id))
    }
}

#[derive(Deserialize)]
struct ThreadStartedMetadata {
    agent_path: Option<String>,
    task_name: Option<String>,
    nickname: Option<String>,
    agent_role: Option<String>,
    model: Option<String>,
    session_source: Option<Value>,
}

impl ThreadStartedMetadata {
    fn thread_spawn(&self) -> Option<ThreadSpawnMetadata> {
        let spawn = self
            .session_source
            .as_ref()?
            .get("subagent")?
            .get("thread_spawn")?;
        let agent_path = spawn
            .get("agent_path")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| self.agent_path.clone());
        Some(ThreadSpawnMetadata {
            parent_thread_id: spawn.get("parent_thread_id")?.as_str()?.to_string(),
            agent_path: agent_path.clone(),
            task_name: spawn
                .get("task_name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| self.task_name.clone())
                .or_else(|| agent_path.as_deref().map(task_name_from_agent_path)),
            agent_role: spawn
                .get("agent_role")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| self.agent_role.clone()),
        })
    }
}

struct ThreadSpawnMetadata {
    parent_thread_id: String,
    agent_path: Option<String>,
    task_name: Option<String>,
    agent_role: Option<String>,
}

fn execution_status_for_rollout_status(status: &RolloutStatus) -> ExecutionStatus {
    match status {
        RolloutStatus::Running => ExecutionStatus::Running,
        RolloutStatus::Completed => ExecutionStatus::Completed,
        RolloutStatus::Failed => ExecutionStatus::Failed,
        RolloutStatus::Aborted => ExecutionStatus::Aborted,
    }
}

fn task_name_from_agent_path(agent_path: &str) -> String {
    agent_path
        .rsplit('/')
        .find(|segment| !segment.is_empty())
        .unwrap_or(agent_path)
        .to_string()
}

#[cfg(test)]
#[path = "thread_tests.rs"]
mod tests;
