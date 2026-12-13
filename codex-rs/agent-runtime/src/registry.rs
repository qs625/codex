use protocol::AgentPath;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
use protocol::error::ProtocolResult as Result;
use rand::prelude::IndexedRandom;
use std::collections::HashMap;
use std::collections::HashSet;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMode {
    #[default]
    Normal,
    Management,
}

/// Tracks live agent metadata and spawn reservations for a user session.
///
/// This structure is used to add limits on the multi-agent capabilities for Codex. In
/// the current implementation, it limits the total number of sub-agents (threads)
/// per user session. It is shared by all agents in the same user session through
/// `AgentControl`.
#[derive(Default)]
pub struct AgentRegistry {
    active_agents: Mutex<ActiveAgents>,
    total_count: AtomicUsize,
    next_registration_reservation_id: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentSubtreeDeletionAdmission {
    Started,
    AlreadyDeleted,
    Conflict,
}

#[derive(Default)]
struct ActiveAgents {
    agents: HashMap<ThreadId, AgentMetadata>,
    registration_reservations: HashMap<ThreadId, u64>,
    deleting_agent_ids: HashSet<ThreadId>,
    deleted_agent_ids: HashSet<ThreadId>,
    used_agent_nicknames: HashSet<String>,
    nickname_reset_count: usize,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentMetadata {
    pub agent_id: Option<ThreadId>,
    pub agent_path: Option<AgentPath>,
    pub agent_nickname: Option<String>,
    pub agent_role: Option<String>,
    pub agent_mode: AgentMode,
    pub last_task_message: Option<String>,
    pub counted: bool,
}

fn format_agent_nickname(name: &str, nickname_reset_count: usize) -> String {
    match nickname_reset_count {
        0 => name.to_string(),
        reset_count => {
            let value = reset_count + 1;
            let suffix = match value % 100 {
                11..=13 => "th",
                _ => match value % 10 {
                    1 => "st", // codespell:ignore
                    2 => "nd", // codespell:ignore
                    3 => "rd", // codespell:ignore
                    _ => "th", // codespell:ignore
                },
            };
            format!("{name} the {value}{suffix}")
        }
    }
}

impl AgentRegistry {
    pub fn reserve_spawn_slot(
        self: &Arc<Self>,
        max_threads: Option<usize>,
    ) -> Result<SpawnReservation> {
        if let Some(max_threads) = max_threads {
            if !self.try_increment_spawned(max_threads) {
                return Err(ProtocolErr::AgentLimitReached { max_threads });
            }
        } else {
            self.total_count.fetch_add(1, Ordering::AcqRel);
        }
        Ok(SpawnReservation {
            state: Arc::clone(self),
            active: true,
            reserved_agent_nickname: None,
        })
    }

    pub fn release_spawned_thread(&self, thread_id: ThreadId) {
        let removed_counted_agent = {
            let mut active_agents = self
                .active_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active_agents
                .agents
                .remove(&thread_id)
                .is_some_and(|metadata| metadata.counted)
        };
        if removed_counted_agent {
            self.total_count.fetch_sub(1, Ordering::AcqRel);
        }
    }

    pub fn release_uncounted_thread_metadata(&self, thread_id: ThreadId) {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents
            .agents
            .get(&thread_id)
            .is_some_and(|metadata| !metadata.counted)
        {
            active_agents.agents.remove(&thread_id);
        }
    }

    pub fn agent_metadata_for_thread(&self, thread_id: ThreadId) -> Option<AgentMetadata> {
        let active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return None;
        }
        active_agents.agents.get(&thread_id).cloned()
    }

    pub fn registered_agents(&self) -> Vec<AgentMetadata> {
        self.active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .registered_agents()
    }

    pub fn agent_is_unavailable(&self, thread_id: ThreadId) -> bool {
        self.active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .agent_is_unavailable(thread_id)
    }

    pub fn agent_is_deleting(&self, thread_id: ThreadId) -> bool {
        self.active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .deleting_agent_ids
            .contains(&thread_id)
    }

    pub fn agent_is_deleted(&self, thread_id: ThreadId) -> bool {
        self.active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .deleted_agent_ids
            .contains(&thread_id)
    }

    pub fn begin_agent_subtree_deletion(
        &self,
        thread_ids: &[ThreadId],
    ) -> AgentSubtreeDeletionAdmission {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if thread_ids.is_empty() {
            return AgentSubtreeDeletionAdmission::Conflict;
        }
        if thread_ids
            .iter()
            .all(|thread_id| active_agents.deleted_agent_ids.contains(thread_id))
        {
            return AgentSubtreeDeletionAdmission::AlreadyDeleted;
        }
        if thread_ids
            .iter()
            .any(|thread_id| active_agents.agent_is_unavailable(*thread_id))
        {
            return AgentSubtreeDeletionAdmission::Conflict;
        }
        active_agents
            .deleting_agent_ids
            .extend(thread_ids.iter().copied());
        AgentSubtreeDeletionAdmission::Started
    }

    pub fn cancel_agent_subtree_deletion(&self, thread_ids: &[ThreadId]) {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for thread_id in thread_ids {
            active_agents.deleting_agent_ids.remove(thread_id);
        }
    }

    pub fn extend_agent_subtree_deletion(
        &self,
        claimed_thread_ids: &[ThreadId],
        thread_ids: &[ThreadId],
    ) -> AgentSubtreeDeletionAdmission {
        let claimed = claimed_thread_ids.iter().copied().collect::<HashSet<_>>();
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if thread_ids.iter().any(|thread_id| {
            active_agents.deleted_agent_ids.contains(thread_id)
                || (active_agents.deleting_agent_ids.contains(thread_id)
                    && !claimed.contains(thread_id))
        }) {
            return AgentSubtreeDeletionAdmission::Conflict;
        }
        active_agents
            .deleting_agent_ids
            .extend(thread_ids.iter().copied());
        AgentSubtreeDeletionAdmission::Started
    }

    pub fn finish_agent_subtree_deletion(&self, thread_ids: &[ThreadId]) {
        let deleted_agent_ids = thread_ids.iter().copied().collect::<HashSet<_>>();
        let removed_count = {
            let mut active_agents = self
                .active_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            active_agents
                .deleting_agent_ids
                .retain(|thread_id| !deleted_agent_ids.contains(thread_id));
            active_agents
                .deleted_agent_ids
                .extend(deleted_agent_ids.iter().copied());
            deleted_agent_ids
                .iter()
                .filter_map(|thread_id| active_agents.agents.remove(thread_id))
                .filter(|metadata| metadata.counted)
                .count()
        };
        if removed_count > 0 {
            self.total_count.fetch_sub(removed_count, Ordering::AcqRel);
        }
    }

    pub fn update_last_task_message(&self, thread_id: ThreadId, last_task_message: String) {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(metadata) = active_agents.agents.get_mut(&thread_id) {
            metadata.last_task_message = Some(last_task_message);
        }
    }

    fn register_agent_metadata_with_outcome(
        &self,
        mut agent_metadata: AgentMetadata,
    ) -> Result<bool> {
        let Some(thread_id) = agent_metadata.agent_id else {
            return Ok(false);
        };
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return Ok(false);
        }
        if active_agents
            .registration_reservations
            .contains_key(&thread_id)
        {
            return Err(ProtocolErr::UnsupportedOperation(
                "agent identity already has an active registration reservation".to_string(),
            ));
        }
        if let Some(existing) = active_agents.agents.get(&thread_id) {
            agent_metadata.counted |= existing.counted;
        }
        if let Some(agent_nickname) = agent_metadata.agent_nickname.clone() {
            active_agents.used_agent_nicknames.insert(agent_nickname);
        }
        active_agents.agents.insert(thread_id, agent_metadata);
        Ok(true)
    }

    pub fn register_agent_metadata(&self, agent_metadata: AgentMetadata) -> Result<()> {
        self.register_agent_metadata_with_outcome(agent_metadata)
            .map(|_| ())
    }

    /// Register a root thread's agent metadata.
    ///
    /// The client owns thread hierarchy and may create multiple root threads
    /// that share the same `agent_path`; the server never enforces path
    /// uniqueness. Metadata is keyed by thread id so duplicate paths coexist
    /// and cleanup that removes by thread id stays leak-free.
    pub fn register_root_agent_metadata_without_uniqueness(
        &self,
        agent_metadata: AgentMetadata,
    ) -> Result<()> {
        let Some(thread_id) = agent_metadata.agent_id else {
            return Err(ProtocolErr::UnsupportedOperation(
                "root agent registration requires a thread id".to_string(),
            ));
        };
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return Ok(());
        }
        active_agents.agents.insert(thread_id, agent_metadata);
        Ok(())
    }

    /// Re-register metadata for a thread that is already loaded in the runtime.
    ///
    /// Unlike spawn admission, this reconciles an existing live fact and therefore
    /// does not enforce the configured maximum. Spawned subagents are restored as
    /// counted so subsequent spawn admission still observes the true live total.
    pub fn rehydrate_live_agent_metadata(
        &self,
        mut agent_metadata: AgentMetadata,
        counted: bool,
    ) -> Result<()> {
        let Some(thread_id) = agent_metadata.agent_id else {
            return Err(ProtocolErr::UnsupportedOperation(
                "live agent rehydration requires a thread id".to_string(),
            ));
        };
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
        }
        let was_counted = active_agents
            .agents
            .get(&thread_id)
            .is_some_and(|metadata| metadata.counted);
        agent_metadata.counted = was_counted || counted;
        if let Some(agent_nickname) = agent_metadata.agent_nickname.clone() {
            active_agents.used_agent_nicknames.insert(agent_nickname);
        }
        if !was_counted && counted {
            self.total_count.fetch_add(1, Ordering::AcqRel);
        }
        active_agents.agents.insert(thread_id, agent_metadata);
        Ok(())
    }

    pub fn reserve_registered_agent_count(
        self: &Arc<Self>,
        agent_metadata: AgentMetadata,
        max_threads: Option<usize>,
    ) -> Result<Option<RegisteredAgentCountReservation>> {
        let Some(thread_id) = agent_metadata.agent_id else {
            return Err(ProtocolErr::UnsupportedOperation(
                "counted agent registration requires a thread id".to_string(),
            ));
        };
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
        }
        if active_agents
            .registration_reservations
            .contains_key(&thread_id)
        {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent `{thread_id}` already has an active registration reservation"
            )));
        }
        let existing = active_agents.agents.get(&thread_id).ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(format!("agent `{thread_id}` is not registered"))
        })?;
        let owns_count = !existing.counted;
        if owns_count && let Some(max_threads) = max_threads {
            if !self.try_increment_spawned(max_threads) {
                return Err(ProtocolErr::AgentLimitReached { max_threads });
            }
        } else if owns_count {
            self.total_count.fetch_add(1, Ordering::AcqRel);
        }
        active_agents
            .agents
            .get_mut(&thread_id)
            .expect("validated owner")
            .counted = true;
        let reservation_id = self
            .next_registration_reservation_id
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        active_agents
            .registration_reservations
            .insert(thread_id, reservation_id);
        Ok(Some(RegisteredAgentCountReservation {
            state: Arc::clone(self),
            thread_id,
            reservation_id,
            owns_count,
            active: true,
        }))
    }

    fn reserve_agent_nickname(&self, names: &[&str], preferred: Option<&str>) -> Option<String> {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let agent_nickname = if let Some(preferred) = preferred {
            preferred.to_string()
        } else {
            if names.is_empty() {
                return None;
            }
            let available_names: Vec<String> = names
                .iter()
                .map(|name| format_agent_nickname(name, active_agents.nickname_reset_count))
                .filter(|name| !active_agents.used_agent_nicknames.contains(name))
                .collect();
            if let Some(name) = available_names.choose(&mut rand::rng()) {
                name.clone()
            } else {
                active_agents.used_agent_nicknames.clear();
                active_agents.nickname_reset_count += 1;
                metrics_api::record_global_counter(
                    metrics_api::MULTI_AGENT_NICKNAME_POOL_RESET_METRIC,
                    /*inc*/ 1,
                    &[],
                );
                format_agent_nickname(
                    names.choose(&mut rand::rng())?,
                    active_agents.nickname_reset_count,
                )
            }
        };
        active_agents
            .used_agent_nicknames
            .insert(agent_nickname.clone());
        Some(agent_nickname)
    }

    fn try_increment_spawned(&self, max_threads: usize) -> bool {
        let mut current = self.total_count.load(Ordering::Acquire);
        loop {
            if current >= max_threads {
                return false;
            }
            match self.total_count.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return true,
                Err(updated) => current = updated,
            }
        }
    }
}

impl ActiveAgents {
    fn agent_is_unavailable(&self, thread_id: ThreadId) -> bool {
        self.deleting_agent_ids.contains(&thread_id) || self.deleted_agent_ids.contains(&thread_id)
    }

    fn registered_agents(&self) -> Vec<AgentMetadata> {
        self.agents
            .values()
            .filter(|metadata| {
                metadata.agent_id.is_some_and(|thread_id| {
                    !self.agent_is_unavailable(thread_id)
                        && !metadata.agent_path.as_ref().is_some_and(AgentPath::is_root)
                })
            })
            .cloned()
            .collect()
    }
}

pub struct SpawnReservation {
    state: Arc<AgentRegistry>,
    active: bool,
    reserved_agent_nickname: Option<String>,
}

pub struct RegisteredAgentCountReservation {
    state: Arc<AgentRegistry>,
    thread_id: ThreadId,
    reservation_id: u64,
    owns_count: bool,
    active: bool,
}

impl RegisteredAgentCountReservation {
    pub fn commit(mut self) {
        let mut agents = self
            .state
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if agents.registration_reservations.get(&self.thread_id) == Some(&self.reservation_id) {
            agents.registration_reservations.remove(&self.thread_id);
        }
        self.active = false;
    }

    pub fn commit_for_parent(&mut self, parent_thread_id: ThreadId) -> bool {
        let mut active_agents = self
            .state
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !self.active
            || active_agents.agent_is_unavailable(self.thread_id)
            || active_agents.agent_is_unavailable(parent_thread_id)
            || active_agents
                .registration_reservations
                .get(&self.thread_id)
                != Some(&self.reservation_id)
            || active_agents.agents.get(&self.thread_id).is_none()
        {
            return false;
        }
        active_agents
            .registration_reservations
            .remove(&self.thread_id);
        self.active = false;
        true
    }
}

impl Drop for RegisteredAgentCountReservation {
    fn drop(&mut self) {
        if !self.active {
            return;
        }
        let demoted = {
            let mut active_agents = self
                .state
                .active_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active_agents
                .registration_reservations
                .get(&self.thread_id)
                != Some(&self.reservation_id)
            {
                return;
            }
            active_agents
                .registration_reservations
                .remove(&self.thread_id);
            self.owns_count
                && active_agents
                    .agents
                    .get_mut(&self.thread_id)
                    .filter(|metadata| metadata.counted)
                    .is_some_and(|metadata| {
                        metadata.counted = false;
                        true
                    })
        };
        if demoted {
            self.state.total_count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

impl SpawnReservation {
    pub fn reserve_agent_nickname_with_preference(
        &mut self,
        names: &[&str],
        preferred: Option<&str>,
    ) -> Result<String> {
        let agent_nickname = self
            .state
            .reserve_agent_nickname(names, preferred)
            .ok_or_else(|| {
                ProtocolErr::UnsupportedOperation("no available agent nicknames".to_string())
            })?;
        self.reserved_agent_nickname = Some(agent_nickname.clone());
        Ok(agent_nickname)
    }

    pub fn commit(self, agent_metadata: AgentMetadata) -> Result<bool> {
        self.commit_with_parent_guard(agent_metadata, None)
    }

    pub fn commit_for_parent(
        self,
        agent_metadata: AgentMetadata,
        parent_thread_id: ThreadId,
    ) -> Result<bool> {
        self.commit_with_parent_guard(agent_metadata, Some(parent_thread_id))
    }

    fn commit_with_parent_guard(
        mut self,
        mut agent_metadata: AgentMetadata,
        _parent_thread_id: Option<ThreadId>,
    ) -> Result<bool> {
        agent_metadata.counted = true;
        let registered = self
            .state
            .register_agent_metadata_with_outcome(agent_metadata)?;
        if registered {
            self.reserved_agent_nickname = None;
            self.active = false;
        } else {
            self.reserved_agent_nickname = None;
        }
        Ok(registered)
    }
}

impl Drop for SpawnReservation {
    fn drop(&mut self) {
        if self.active {
            self.state.total_count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
