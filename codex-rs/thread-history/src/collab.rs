use super::ThreadHistoryBuilder;
use app_server_protocol::CollabAgentState;
use app_server_protocol::CollabAgentTool;
use app_server_protocol::CollabAgentToolCallStatus;
use app_server_protocol::ThreadItem;
use app_server_protocol::ThreadLifecycleFinalStatus;
use app_server_protocol::ThreadLifecycleStatus;
use protocol::protocol::AgentStatus;
use std::collections::HashMap;

impl ThreadHistoryBuilder {
    pub(super) fn handle_collab_agent_spawn_begin(
        &mut self,
        payload: &protocol::protocol::CollabAgentSpawnBeginEvent,
    ) {
        let item = ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::SpawnAgent,
            status: CollabAgentToolCallStatus::InProgress,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: Vec::new(),
            receiver_paths: Vec::new(),
            timeout_ms: None,
            prompt: Some(payload.prompt.clone()),
            content_parts: Vec::new(),
            model: Some(payload.model.clone()),
            reasoning_effort: Some(payload.reasoning_effort.clone()),
            agents_states: HashMap::new(),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_collab_agent_spawn_end(
        &mut self,
        payload: &protocol::protocol::CollabAgentSpawnEndEvent,
    ) {
        let has_receiver = payload.new_thread_id.is_some();
        let status = match &payload.status {
            AgentStatus::Errored(_) | AgentStatus::NotFound => CollabAgentToolCallStatus::Failed,
            _ if has_receiver => CollabAgentToolCallStatus::Completed,
            _ => CollabAgentToolCallStatus::Failed,
        };
        let (receiver_thread_ids, agents_states) = match &payload.new_thread_id {
            Some(id) => {
                let receiver_id = id.to_string();
                let mut received_status = CollabAgentState::from(payload.status.clone());
                received_status.path = payload.new_agent_path.clone();
                received_status.agent_nickname = payload.new_agent_nickname.clone();
                received_status.agent_role = payload.new_agent_role.clone();
                (
                    vec![receiver_id.clone()],
                    [(receiver_id, received_status)].into_iter().collect(),
                )
            }
            None => (Vec::new(), HashMap::new()),
        };
        self.upsert_item_in_current_turn(ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::SpawnAgent,
            status,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids,
            receiver_paths: payload.new_agent_path.clone().into_iter().collect(),
            timeout_ms: None,
            prompt: Some(payload.prompt.clone()),
            content_parts: Vec::new(),
            model: Some(payload.model.clone()),
            reasoning_effort: Some(payload.reasoning_effort.clone()),
            agents_states,
        });
    }

    pub(super) fn handle_collab_agent_interaction_begin(
        &mut self,
        payload: &protocol::protocol::CollabAgentInteractionBeginEvent,
    ) {
        let item = ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::SendInput,
            status: CollabAgentToolCallStatus::InProgress,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: vec![payload.receiver_thread_id.to_string()],
            receiver_paths: vec![payload.receiver_agent_path.clone()],
            timeout_ms: None,
            prompt: Some(payload.prompt.clone()),
            content_parts: payload
                .content_parts
                .clone()
                .into_iter()
                .map(Into::into)
                .collect(),
            model: None,
            reasoning_effort: None,
            agents_states: HashMap::new(),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_collab_agent_interaction_end(
        &mut self,
        payload: &protocol::protocol::CollabAgentInteractionEndEvent,
    ) {
        let status = if payload.delivery_succeeded {
            CollabAgentToolCallStatus::Completed
        } else {
            CollabAgentToolCallStatus::Failed
        };
        let receiver_id = payload.receiver_thread_id.to_string();
        let mut received_status = CollabAgentState::from(payload.status.clone());
        received_status.path = Some(payload.receiver_agent_path.clone());
        received_status.agent_nickname = payload.receiver_agent_nickname.clone();
        received_status.agent_role = payload.receiver_agent_role.clone();
        self.upsert_item_in_current_turn(ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::SendInput,
            status,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: vec![receiver_id.clone()],
            receiver_paths: vec![payload.receiver_agent_path.clone()],
            timeout_ms: None,
            prompt: Some(payload.prompt.clone()),
            content_parts: payload
                .content_parts
                .clone()
                .into_iter()
                .map(Into::into)
                .collect(),
            model: None,
            reasoning_effort: None,
            agents_states: [(receiver_id, received_status)].into_iter().collect(),
        });
    }

    pub(super) fn handle_collab_list_agents_begin(
        &mut self,
        payload: &protocol::protocol::CollabListAgentsBeginEvent,
    ) {
        let item = ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::ListAgents,
            status: CollabAgentToolCallStatus::InProgress,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: Vec::new(),
            receiver_paths: Vec::new(),
            timeout_ms: None,
            prompt: payload.path_prefix.clone(),
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states: HashMap::new(),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_collab_list_agents_end(
        &mut self,
        payload: &protocol::protocol::CollabListAgentsEndEvent,
    ) {
        let receiver_paths: Vec<String> = payload
            .agents
            .iter()
            .map(|agent| agent.agent_path.clone())
            .collect();
        let agents_states = payload
            .agents
            .iter()
            .map(|agent| {
                let mut state = CollabAgentState::from(agent.lifecycle_status.clone());
                state.path = Some(agent.agent_path.clone());
                state.agent_nickname = agent.agent_nickname.clone();
                state.agent_role = agent.agent_role.clone();
                (agent.agent_path.clone(), state)
            })
            .collect();
        self.upsert_item_in_current_turn(ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::ListAgents,
            status: if payload.success {
                CollabAgentToolCallStatus::Completed
            } else {
                CollabAgentToolCallStatus::Failed
            },
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: Vec::new(),
            receiver_paths,
            timeout_ms: None,
            prompt: payload.path_prefix.clone(),
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states,
        });
    }

    pub(super) fn handle_collab_waiting_begin(
        &mut self,
        payload: &protocol::protocol::CollabWaitingBeginEvent,
    ) {
        let item = ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::Wait,
            status: CollabAgentToolCallStatus::InProgress,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids: payload
                .receiver_thread_ids
                .iter()
                .map(ToString::to_string)
                .collect(),
            receiver_paths: payload
                .receiver_agents
                .iter()
                .filter_map(|agent| agent.agent_path.clone())
                .collect(),
            timeout_ms: Some(payload.timeout_ms),
            prompt: None,
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states: HashMap::new(),
        };
        self.upsert_item_in_current_turn(item);
    }

    pub(super) fn handle_collab_waiting_end(
        &mut self,
        payload: &protocol::protocol::CollabWaitingEndEvent,
    ) {
        let status = if payload.lifecycle_statuses.values().any(|status| {
            matches!(
                status,
                ThreadLifecycleStatus::Final {
                    result: ThreadLifecycleFinalStatus::Errored { .. }
                } | ThreadLifecycleStatus::NotLoaded
                    | ThreadLifecycleStatus::SystemError { .. }
            )
        }) {
            CollabAgentToolCallStatus::Failed
        } else {
            CollabAgentToolCallStatus::Completed
        };
        let mut receiver_thread_ids: Vec<String> = payload
            .lifecycle_statuses
            .keys()
            .map(ToString::to_string)
            .collect();
        receiver_thread_ids.sort();
        let agents_states = payload
            .lifecycle_statuses
            .iter()
            .map(|(id, status)| {
                let mut state = CollabAgentState::from(status.clone());
                let entry = payload
                    .agent_lifecycles
                    .iter()
                    .find(|entry| entry.thread_id == *id);
                state.path = entry.and_then(|entry| entry.agent_path.clone());
                state.agent_nickname = entry.and_then(|entry| entry.agent_nickname.clone());
                state.agent_role = entry.and_then(|entry| entry.agent_role.clone());
                (id.to_string(), state)
            })
            .collect();
        self.upsert_item_in_current_turn(ThreadItem::CollabAgentToolCall {
            id: payload.call_id.clone(),
            tool: CollabAgentTool::Wait,
            status,
            sender_thread_id: payload.sender_thread_id.to_string(),
            sender_path: payload.sender_agent_path.clone(),
            receiver_thread_ids,
            receiver_paths: payload
                .agent_lifecycles
                .iter()
                .filter_map(|entry| entry.agent_path.clone())
                .collect(),
            timeout_ms: Some(payload.timeout_ms),
            prompt: None,
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states,
        });
    }

    pub(super) fn handle_collab_close_begin(
        &mut self,
        payload: &protocol::protocol::CollabCloseBeginEvent,
    ) {
        self.push_collab_begin(
            &payload.call_id,
            CollabAgentTool::CloseAgent,
            &payload.sender_thread_id,
            &payload.sender_agent_path,
            &payload.receiver_thread_id,
            &payload.receiver_agent_path,
        );
    }

    pub(super) fn handle_collab_close_end(
        &mut self,
        payload: &protocol::protocol::CollabCloseEndEvent,
    ) {
        self.push_collab_end(
            &payload.call_id,
            CollabAgentTool::CloseAgent,
            &payload.status,
            &payload.sender_thread_id,
            &payload.sender_agent_path,
            &payload.receiver_thread_id,
            &payload.receiver_agent_path,
            payload.receiver_agent_nickname.clone(),
            payload.receiver_agent_role.clone(),
        );
    }

    pub(super) fn handle_collab_resume_begin(
        &mut self,
        payload: &protocol::protocol::CollabResumeBeginEvent,
    ) {
        self.push_collab_begin(
            &payload.call_id,
            CollabAgentTool::ResumeAgent,
            &payload.sender_thread_id,
            &payload.sender_agent_path,
            &payload.receiver_thread_id,
            &payload.receiver_agent_path,
        );
    }

    pub(super) fn handle_collab_resume_end(
        &mut self,
        payload: &protocol::protocol::CollabResumeEndEvent,
    ) {
        self.push_collab_end(
            &payload.call_id,
            CollabAgentTool::ResumeAgent,
            &payload.status,
            &payload.sender_thread_id,
            &payload.sender_agent_path,
            &payload.receiver_thread_id,
            &payload.receiver_agent_path,
            payload.receiver_agent_nickname.clone(),
            payload.receiver_agent_role.clone(),
        );
    }

    fn push_collab_begin(
        &mut self,
        call_id: &str,
        tool: CollabAgentTool,
        sender_thread_id: &protocol::ThreadId,
        sender_agent_path: &str,
        receiver_thread_id: &protocol::ThreadId,
        receiver_agent_path: &str,
    ) {
        let item = ThreadItem::CollabAgentToolCall {
            id: call_id.to_string(),
            tool,
            status: CollabAgentToolCallStatus::InProgress,
            sender_thread_id: sender_thread_id.to_string(),
            sender_path: sender_agent_path.to_string(),
            receiver_thread_ids: vec![receiver_thread_id.to_string()],
            receiver_paths: vec![receiver_agent_path.to_string()],
            timeout_ms: None,
            prompt: None,
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states: HashMap::new(),
        };
        self.upsert_item_in_current_turn(item);
    }

    fn push_collab_end(
        &mut self,
        call_id: &str,
        tool: CollabAgentTool,
        payload_status: &AgentStatus,
        sender_thread_id: &protocol::ThreadId,
        sender_agent_path: &str,
        receiver_thread_id: &protocol::ThreadId,
        receiver_agent_path: &str,
        receiver_agent_nickname: Option<String>,
        receiver_agent_role: Option<String>,
    ) {
        let status = match payload_status {
            AgentStatus::Errored(_) | AgentStatus::NotFound => CollabAgentToolCallStatus::Failed,
            _ => CollabAgentToolCallStatus::Completed,
        };
        let receiver_id = receiver_thread_id.to_string();
        let mut state = CollabAgentState::from(payload_status.clone());
        state.path = Some(receiver_agent_path.to_string());
        state.agent_nickname = receiver_agent_nickname;
        state.agent_role = receiver_agent_role;
        let agents_states = [(receiver_id.clone(), state)].into_iter().collect();
        self.upsert_item_in_current_turn(ThreadItem::CollabAgentToolCall {
            id: call_id.to_string(),
            tool,
            status,
            sender_thread_id: sender_thread_id.to_string(),
            sender_path: sender_agent_path.to_string(),
            receiver_thread_ids: vec![receiver_id],
            receiver_paths: vec![receiver_agent_path.to_string()],
            timeout_ms: None,
            prompt: None,
            content_parts: Vec::new(),
            model: None,
            reasoning_effort: None,
            agents_states,
        });
    }
}
