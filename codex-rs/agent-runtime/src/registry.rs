use protocol::AgentPath;
use protocol::ThreadId;
use protocol::error::ProtocolErr;
use protocol::error::ProtocolResult as Result;
use protocol::protocol::SessionSource;
use protocol::protocol::SubAgentSource;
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
    next_path_reservation_id: AtomicU64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgentSubtreeDeletionAdmission {
    Started,
    AlreadyDeleted,
    Conflict,
}

#[derive(Default)]
struct ActiveAgents {
    agent_tree: HashMap<String, AgentMetadata>,
    path_reservations: HashMap<String, u64>,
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

fn session_depth(session_source: &SessionSource) -> i32 {
    match session_source {
        SessionSource::SubAgent(SubAgentSource::ThreadSpawn { depth, .. }) => *depth,
        SessionSource::SubAgent(_) => 0,
        _ => 0,
    }
}

pub fn next_thread_spawn_depth(session_source: &SessionSource) -> i32 {
    session_depth(session_source).saturating_add(1)
}

pub fn exceeds_thread_spawn_depth_limit(depth: i32, max_depth: i32) -> bool {
    depth > max_depth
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
            reserved_agent_path: None,
        })
    }

    pub fn reserve_agent_path_registration(
        self: &Arc<Self>,
        agent_path: &AgentPath,
    ) -> Result<AgentPathReservation> {
        self.reserve_agent_path_registration_for_thread(agent_path, /*expected_thread_id*/ None)
    }

    /// Reserve a path registration for a known thread.
    ///
    /// A resume may find leftover metadata for the same thread (an uncounted
    /// placeholder) or a bare placeholder without an owner. Those can be
    /// reclaimed because the caller is re-establishing the same path. A
    /// different thread's entry, or a counted entry, is still a real conflict.
    pub fn reserve_agent_path_registration_for_thread(
        self: &Arc<Self>,
        agent_path: &AgentPath,
        expected_thread_id: Option<ThreadId>,
    ) -> Result<AgentPathReservation> {
        let reservation_id = self.reserve_agent_path(agent_path, expected_thread_id)?;
        Ok(AgentPathReservation {
            state: Arc::clone(self),
            active: true,
            reserved_agent_path: Some(agent_path.clone()),
            reservation_id,
        })
    }

    pub fn release_spawned_thread(&self, thread_id: ThreadId) {
        let removed_counted_agent = {
            let mut active_agents = self
                .active_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let removed_key = active_agents
                .agent_tree
                .iter()
                .find_map(|(key, metadata)| (metadata.agent_id == Some(thread_id)).then_some(key))
                .cloned();
            removed_key
                .and_then(|key| active_agents.agent_tree.remove(key.as_str()))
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
        let removed_key = active_agents
            .agent_tree
            .iter()
            .find_map(|(key, metadata)| {
                (metadata.agent_id == Some(thread_id) && !metadata.counted).then_some(key)
            })
            .cloned();
        if let Some(key) = removed_key {
            active_agents.agent_tree.remove(key.as_str());
        }
    }

    pub fn register_root_thread(&self, thread_id: ThreadId) {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active_agents
            .agent_tree
            .entry(AgentPath::ROOT.to_string())
            .or_insert_with(|| AgentMetadata {
                agent_id: Some(thread_id),
                agent_path: Some(AgentPath::root()),
                ..Default::default()
            });
    }

    pub fn agent_id_for_path(&self, agent_path: &AgentPath) -> Option<ThreadId> {
        let active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        active_agents
            .agent_tree
            .get(agent_path.as_str())
            .and_then(|metadata| metadata.agent_id)
            .filter(|thread_id| !active_agents.agent_is_unavailable(*thread_id))
    }

    pub fn agent_metadata_for_thread(&self, thread_id: ThreadId) -> Option<AgentMetadata> {
        let active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return None;
        }
        active_agents
            .agent_tree
            .values()
            .find(|metadata| metadata.agent_id == Some(thread_id))
            .cloned()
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
            #[expect(
                clippy::needless_collect,
                reason = "keys must be collected before mutating agent_tree so we do not remove while iterating"
            )]
            let removed_keys = active_agents
                .agent_tree
                .iter()
                .filter_map(|(key, metadata)| {
                    metadata
                        .agent_id
                        .is_some_and(|thread_id| deleted_agent_ids.contains(&thread_id))
                        .then(|| key.clone())
                })
                .collect::<Vec<_>>();
            removed_keys
                .into_iter()
                .filter_map(|key| active_agents.agent_tree.remove(key.as_str()))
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
        if let Some(metadata) = active_agents
            .agent_tree
            .values_mut()
            .find(|metadata| metadata.agent_id == Some(thread_id))
        {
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
        let key = agent_metadata
            .agent_path
            .as_ref()
            .map(ToString::to_string)
            .unwrap_or_else(|| format!("thread:{thread_id}"));
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.agent_is_unavailable(thread_id) {
            return Ok(false);
        }
        if active_agents.path_reservations.contains_key(key.as_str()) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent path `{key}` already exists"
            )));
        }
        if let Some(existing) = active_agents.agent_tree.get(key.as_str()) {
            if existing.agent_id != Some(thread_id) {
                return Err(ProtocolErr::UnsupportedOperation(format!(
                    "agent path `{key}` already exists"
                )));
            }
            agent_metadata.counted |= existing.counted;
        }
        let previous_entry =
            active_agents
                .agent_tree
                .iter()
                .find_map(|(candidate_key, metadata)| {
                    (metadata.agent_id == Some(thread_id) && candidate_key != &key)
                        .then(|| (candidate_key.clone(), metadata.counted))
                });
        if previous_entry.as_ref().is_some_and(|(previous_key, _)| {
            active_agents.path_reservations.contains_key(previous_key)
        }) {
            return Err(ProtocolErr::UnsupportedOperation(
                "agent identity already has an active path reservation".to_string(),
            ));
        }
        if let Some((previous_key, previous_counted)) = previous_entry {
            agent_metadata.counted |= previous_counted;
            active_agents.agent_tree.remove(previous_key.as_str());
        }
        if let Some(agent_nickname) = agent_metadata.agent_nickname.clone() {
            active_agents.used_agent_nicknames.insert(agent_nickname);
        }
        active_agents.agent_tree.insert(key, agent_metadata);
        Ok(true)
    }

    fn commit_reserved_agent_metadata(
        &self,
        reserved_agent_path: &AgentPath,
        reservation_id: u64,
        mut agent_metadata: AgentMetadata,
        counted: bool,
        parent_thread_id: Option<ThreadId>,
    ) -> Result<bool> {
        let Some(thread_id) = agent_metadata.agent_id else {
            return Err(ProtocolErr::UnsupportedOperation(
                "reserved agent path commit requires a thread id".to_string(),
            ));
        };
        if agent_metadata.agent_path.as_ref() != Some(reserved_agent_path) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "reserved agent path `{reserved_agent_path}` does not match committed metadata"
            )));
        }
        let key = reserved_agent_path.to_string();
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.path_reservations.get(key.as_str()) != Some(&reservation_id) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent path reservation for `{key}` is no longer active"
            )));
        }
        if active_agents.agent_is_unavailable(thread_id)
            || parent_thread_id.is_some_and(|parent| active_agents.agent_is_unavailable(parent))
        {
            active_agents.path_reservations.remove(key.as_str());
            active_agents.agent_tree.remove(key.as_str());
            return Ok(false);
        }
        let previous_key = active_agents
            .agent_tree
            .iter()
            .find_map(|(candidate_key, metadata)| {
                (metadata.agent_id == Some(thread_id) && candidate_key != &key)
                    .then(|| candidate_key.clone())
            });
        if let Some(previous_key) = previous_key {
            active_agents.agent_tree.remove(previous_key.as_str());
        }
        agent_metadata.counted = counted;
        if let Some(agent_nickname) = agent_metadata.agent_nickname.clone() {
            active_agents.used_agent_nicknames.insert(agent_nickname);
        }
        active_agents.path_reservations.remove(key.as_str());
        active_agents.agent_tree.insert(key, agent_metadata);
        Ok(true)
    }

    pub fn register_agent_metadata(&self, agent_metadata: AgentMetadata) -> Result<()> {
        self.register_agent_metadata_with_outcome(agent_metadata)
            .map(|_| ())
    }

    /// Register a root thread's agent metadata without path uniqueness.
    ///
    /// The client owns thread hierarchy and may create multiple root threads
    /// that share the same `agent_path`; the server must not reject or merge
    /// them. Root metadata is therefore stored under a single thread-keyed
    /// entry (never a path key), so duplicate paths coexist and cleanup that
    /// removes by thread id stays leak-free. Root threads remain discoverable
    /// by id via `agent_metadata_for_thread`, which child spawns use to derive
    /// the parent path.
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
        // Drop any stale entries that already point at this thread so the
        // thread-keyed entry below is the single source of truth.
        let stale_keys: Vec<String> = active_agents
            .agent_tree
            .iter()
            .filter_map(|(key, metadata)| {
                (metadata.agent_id == Some(thread_id)).then(|| key.clone())
            })
            .collect();
        for key in stale_keys {
            active_agents.agent_tree.remove(&key);
        }
        active_agents
            .agent_tree
            .insert(format!("thread:{thread_id}"), agent_metadata);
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
        let Some(agent_path) = agent_metadata.agent_path.as_ref() else {
            return Err(ProtocolErr::UnsupportedOperation(
                "live agent rehydration requires an agent path".to_string(),
            ));
        };
        let key = agent_path.to_string();
        {
            let mut active_agents = self
                .active_agents
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if active_agents.agent_is_unavailable(thread_id) {
                return Err(ProtocolErr::ThreadNotFound(thread_id));
            }
            if active_agents.path_reservations.contains_key(key.as_str()) {
                return Err(ProtocolErr::UnsupportedOperation(format!(
                    "agent path `{agent_path}` already has an active reservation"
                )));
            }
            if let Some(existing) = active_agents.agent_tree.get(key.as_str())
                && existing.agent_id != Some(thread_id)
            {
                return Err(ProtocolErr::UnsupportedOperation(format!(
                    "agent path `{agent_path}` already exists"
                )));
            }
            let previous_entry =
                active_agents
                    .agent_tree
                    .iter()
                    .find_map(|(candidate_key, metadata)| {
                        (metadata.agent_id == Some(thread_id))
                            .then(|| (candidate_key.clone(), metadata.counted))
                    });
            if previous_entry.as_ref().is_some_and(|(previous_key, _)| {
                active_agents.path_reservations.contains_key(previous_key)
            }) {
                return Err(ProtocolErr::UnsupportedOperation(
                    "agent identity already has an active path reservation".to_string(),
                ));
            }
            let was_counted = previous_entry
                .as_ref()
                .is_some_and(|(_, was_counted)| *was_counted);
            if let Some((previous_key, _)) = previous_entry
                && previous_key != key
            {
                active_agents.agent_tree.remove(previous_key.as_str());
            }
            agent_metadata.counted = was_counted || counted;
            if let Some(agent_nickname) = agent_metadata.agent_nickname.clone() {
                active_agents.used_agent_nicknames.insert(agent_nickname);
            }
            if !was_counted && counted {
                self.total_count.fetch_add(1, Ordering::AcqRel);
            }
            active_agents.agent_tree.insert(key, agent_metadata);
        }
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
        let Some(agent_path) = agent_metadata.agent_path else {
            return Err(ProtocolErr::UnsupportedOperation(
                "counted agent registration requires an agent path".to_string(),
            ));
        };
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let key = agent_path.to_string();
        if active_agents.agent_is_unavailable(thread_id) {
            return Err(ProtocolErr::ThreadNotFound(thread_id));
        }
        if active_agents.path_reservations.contains_key(key.as_str()) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent path `{agent_path}` already has an active reservation"
            )));
        }
        let existing = active_agents.agent_tree.get(key.as_str()).ok_or_else(|| {
            ProtocolErr::UnsupportedOperation(format!("agent path `{agent_path}` is not registered"))
        })?;
        if existing.agent_id != Some(thread_id) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent path `{agent_path}` already exists"
            )));
        }
        let owns_count = !existing.counted;
        if owns_count && let Some(max_threads) = max_threads {
            if !self.try_increment_spawned(max_threads) {
                return Err(ProtocolErr::AgentLimitReached { max_threads });
            }
        } else if owns_count {
            self.total_count.fetch_add(1, Ordering::AcqRel);
        }
        active_agents
            .agent_tree
            .get_mut(&key)
            .expect("validated owner")
            .counted = true;
        let reservation_id = self
            .next_path_reservation_id
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        active_agents.path_reservations.insert(key, reservation_id);
        Ok(Some(RegisteredAgentCountReservation {
            state: Arc::clone(self),
            thread_id,
            agent_path,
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

    fn reserve_agent_path(
        &self,
        agent_path: &AgentPath,
        expected_thread_id: Option<ThreadId>,
    ) -> Result<u64> {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.path_reservations.contains_key(agent_path.as_str()) {
            return Err(ProtocolErr::UnsupportedOperation(format!(
                "agent path `{agent_path}` already exists"
            )));
        }
        if let Some(existing) = active_agents.agent_tree.get(agent_path.as_str()) {
            let reclaimable_placeholder = existing.agent_id.is_none();
            let reclaimable_same_thread = expected_thread_id.is_some()
                && existing.agent_id == expected_thread_id
                && !existing.counted;
            if !reclaimable_placeholder && !reclaimable_same_thread {
                return Err(ProtocolErr::UnsupportedOperation(format!(
                    "agent path `{agent_path}` already exists"
                )));
            }
        }
        let reservation_id = self
            .next_path_reservation_id
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        active_agents.agent_tree.insert(
            agent_path.to_string(),
            AgentMetadata {
                agent_path: Some(agent_path.clone()),
                ..Default::default()
            },
        );
        active_agents
            .path_reservations
            .insert(agent_path.to_string(), reservation_id);
        Ok(reservation_id)
    }

    fn release_reserved_agent_path(&self, agent_path: &AgentPath, reservation_id: u64) {
        let mut active_agents = self
            .active_agents
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if active_agents.path_reservations.get(agent_path.as_str()) == Some(&reservation_id) {
            active_agents.path_reservations.remove(agent_path.as_str());
            active_agents.agent_tree.remove(agent_path.as_str());
        }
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
        self.agent_tree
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
    reserved_agent_path: Option<(AgentPath, u64)>,
}

pub struct AgentPathReservation {
    state: Arc<AgentRegistry>,
    active: bool,
    reserved_agent_path: Option<AgentPath>,
    reservation_id: u64,
}

pub struct RegisteredAgentCountReservation {
    state: Arc<AgentRegistry>,
    thread_id: ThreadId,
    agent_path: AgentPath,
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
        if agents.path_reservations.get(self.agent_path.as_str()) == Some(&self.reservation_id) {
            agents.path_reservations.remove(self.agent_path.as_str());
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
                .path_reservations
                .get(self.agent_path.as_str())
                != Some(&self.reservation_id)
            || active_agents
                .agent_tree
                .get(self.agent_path.as_str())
                .is_none_or(|metadata| {
                    metadata.agent_id != Some(self.thread_id)
                        || metadata.agent_path.as_ref() != Some(&self.agent_path)
                })
        {
            return false;
        }
        active_agents
            .path_reservations
            .remove(self.agent_path.as_str());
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
                .path_reservations
                .get(self.agent_path.as_str())
                != Some(&self.reservation_id)
            {
                return;
            }
            active_agents
                .path_reservations
                .remove(self.agent_path.as_str());
            self.owns_count
                && active_agents
                    .agent_tree
                    .get_mut(self.agent_path.as_str())
                    .filter(|metadata| {
                        metadata.agent_id == Some(self.thread_id) && metadata.counted
                    })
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

impl AgentPathReservation {
    pub fn commit(mut self, agent_metadata: AgentMetadata) -> Result<()> {
        let reserved_agent_path = self.reserved_agent_path.as_ref().ok_or_else(|| {
            ProtocolErr::UnsupportedOperation("agent path reservation is no longer active".to_string())
        })?;
        if self.state.commit_reserved_agent_metadata(
            reserved_agent_path,
            self.reservation_id,
            agent_metadata,
            /*counted*/ false,
            None,
        )? {
            self.reserved_agent_path = None;
            self.active = false;
        }
        Ok(())
    }
}

impl Drop for AgentPathReservation {
    fn drop(&mut self) {
        if self.active
            && let Some(agent_path) = self.reserved_agent_path.take()
        {
            self.state
                .release_reserved_agent_path(&agent_path, self.reservation_id);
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

    pub fn reserve_agent_path(&mut self, agent_path: &AgentPath) -> Result<()> {
        if let Some((reserved_agent_path, _)) = self.reserved_agent_path.as_ref() {
            return if reserved_agent_path == agent_path {
                Ok(())
            } else {
                Err(ProtocolErr::UnsupportedOperation(format!(
                    "spawn reservation already owns agent path `{reserved_agent_path}`"
                )))
            };
        }
        let reservation_id = self
            .state
            .reserve_agent_path(agent_path, /*expected_thread_id*/ None)?;
        self.reserved_agent_path = Some((agent_path.clone(), reservation_id));
        Ok(())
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
        parent_thread_id: Option<ThreadId>,
    ) -> Result<bool> {
        let registered =
            if let Some((agent_path, reservation_id)) = self.reserved_agent_path.as_ref() {
                self.state.commit_reserved_agent_metadata(
                    agent_path,
                    *reservation_id,
                    agent_metadata,
                    /*counted*/ true,
                    parent_thread_id,
                )?
            } else {
                if let Some(agent_path) = agent_metadata.agent_path.as_ref() {
                    return Err(ProtocolErr::UnsupportedOperation(format!(
                        "agent path `{agent_path}` requires an active spawn reservation"
                    )));
                }
                agent_metadata.counted = true;
                self.state
                    .register_agent_metadata_with_outcome(agent_metadata)?
            };
        if registered {
            self.reserved_agent_nickname = None;
            self.reserved_agent_path = None;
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
            if let Some((agent_path, reservation_id)) = self.reserved_agent_path.take() {
                self.state
                    .release_reserved_agent_path(&agent_path, reservation_id);
            }
            self.state.total_count.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
