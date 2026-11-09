//! Replays persisted token usage snapshots when a client attaches to an existing thread.
//!
//! The message processor decides when replay is allowed and preserves JSON-RPC response
//! ordering. This module owns notification construction and the attribution rules that
//! map the latest persisted `TokenCount` back to a protocol turn id.
//!
//! Rollout histories can contain explicit turn ids or generated turn ids. When explicit
//! ids do not match the rebuilt thread, replay falls back to the active turn position at
//! the time the `TokenCount` was persisted so the notification still targets the
//! corresponding rebuilt turn.

use std::sync::Arc;

use app_server_protocol::ServerNotification;
use app_server_protocol::Thread;
use app_server_protocol::ThreadTokenUsage;
use app_server_protocol::ThreadTokenUsageUpdatedNotification;
use app_server_protocol::Turn;
use protocol::ThreadId;
use protocol::protocol::EventMsg;
use protocol::protocol::RolloutItem;

use super::context_usage_replay::ReplayThreadUsageSnapshot;
use super::context_usage_replay::latest_completed_or_last_turn_id;
use super::context_usage_replay::latest_usage_turn_id_from_rollout_items;
use crate::outgoing_message::ConnectionId;
use crate::outgoing_message::OutgoingMessageSender;

/// Sends a restored token usage update to the connection that attached to a thread.
///
/// This is lifecycle replay rather than a model event: the rollout already contains
/// the original `TokenCount`, and emitting through `send_event` here would duplicate
/// persisted usage records. Keeping replay connection-scoped also avoids
/// surprising other subscribers with a historical usage update while they may be
/// rendering live turn events.
pub(super) async fn send_thread_token_usage_update_to_connection(
    outgoing: &Arc<OutgoingMessageSender>,
    connection_id: ConnectionId,
    thread_id: ThreadId,
    thread: &Thread,
    usage_snapshot: &ReplayThreadUsageSnapshot,
    token_usage_turn_id: Option<String>,
) {
    let Some(info) = usage_snapshot.token_usage.clone() else {
        return;
    };
    let notification = ThreadTokenUsageUpdatedNotification {
        thread_id: thread_id.to_string(),
        turn_id: token_usage_turn_id.unwrap_or_else(|| latest_completed_or_last_turn_id(thread)),
        token_usage: ThreadTokenUsage::from(info),
    };
    outgoing
        .send_server_notification_to_connections(
            &[connection_id],
            ServerNotification::ThreadTokenUsageUpdated(notification),
        )
        .await;
}

pub(super) fn latest_thread_token_usage_from_rollout_items(
    rollout_items: &[RolloutItem],
) -> Option<ThreadTokenUsage> {
    rollout_items
        .iter()
        .rev()
        .find_map(thread_token_usage_from_rollout_item)
}

pub(super) fn thread_token_usage_from_rollout_item(item: &RolloutItem) -> Option<ThreadTokenUsage> {
    match item {
        RolloutItem::EventMsg(EventMsg::TokenCount(token_count_event)) => {
            token_count_event.info.clone().map(Into::into)
        }
        RolloutItem::ResponseItem(_)
        | RolloutItem::Compacted(_)
        | RolloutItem::TurnContext(_)
        | RolloutItem::SessionMeta(_)
        | RolloutItem::EventMsg(_) => None,
    }
}

pub(super) fn latest_token_usage_turn_id_from_rollout_items(
    rollout_items: &[RolloutItem],
    turns: &[Turn],
) -> Option<String> {
    latest_usage_turn_id_from_rollout_items(rollout_items, turns, |event| {
        matches!(event, EventMsg::TokenCount(_))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use protocol::protocol::AgentMessageEvent;
    use protocol::protocol::TokenCountEvent;
    use protocol::protocol::UserMessageEvent;
    use thread_history::build_turns_from_rollout_items;

    #[test]
    fn replay_attribution_uses_already_loaded_history() {
        let rollout_items = token_usage_history();
        let turns = build_turns_from_rollout_items(&rollout_items);

        assert_eq!(
            latest_token_usage_turn_id_from_rollout_items(&rollout_items, turns.as_slice()),
            Some(turns[0].id.clone())
        );
    }

    #[test]
    fn replay_extracts_latest_token_usage() {
        let rollout_items = token_usage_history();

        let usage = latest_thread_token_usage_from_rollout_items(rollout_items.as_slice())
            .expect("token usage");

        assert_eq!(usage.total.total_tokens, 150);
        assert_eq!(usage.last.total_tokens, 90);
        assert_eq!(usage.model_context_window, Some(200_000));
    }

    #[test]
    fn replay_attribution_falls_back_to_rebuilt_turn_position() {
        let rollout_items = token_usage_history();
        let mut turns = build_turns_from_rollout_items(&rollout_items);
        turns[0].id = "rebuilt-turn-id".to_string();

        assert_eq!(
            latest_token_usage_turn_id_from_rollout_items(&rollout_items, turns.as_slice()),
            Some("rebuilt-turn-id".to_string())
        );
    }

    fn token_usage_history() -> Vec<RolloutItem> {
        vec![
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "first turn".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
            RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
                message: "first answer".to_string(),
                phase: None,
                memory_citation: None,
            })),
            RolloutItem::EventMsg(EventMsg::TokenCount(TokenCountEvent {
                cache_usage: None,
                info: Some(protocol::protocol::TokenUsageInfo {
                    total_token_usage: protocol::protocol::TokenUsage {
                        input_tokens: 120,
                        cached_input_tokens: 20,
                        output_tokens: 30,
                        reasoning_output_tokens: 10,
                        total_tokens: 150,
                    },
                    last_token_usage: protocol::protocol::TokenUsage {
                        input_tokens: 70,
                        cached_input_tokens: 10,
                        output_tokens: 20,
                        reasoning_output_tokens: 5,
                        total_tokens: 90,
                    },
                    model_context_window: Some(200_000),
                }),
                rate_limits: None,
            })),
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "second turn".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
        ]
    }
}
