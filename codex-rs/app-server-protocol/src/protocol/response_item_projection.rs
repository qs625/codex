use crate::protocol::CollabAgentState;
use crate::protocol::CommandExecutionNotificationKind;
use crate::protocol::CommandWaitNotificationKind;
use crate::protocol::CommandWaitStatus;
use crate::protocol::ThreadItem;
use crate::protocol::UserInput;
use protocol::models::CommandExecutionNotificationKind as CoreCommandExecutionNotificationKind;
use protocol::models::CommandWaitNotificationKind as CoreCommandWaitNotificationKind;
use protocol::models::CommandWaitStatus as CoreCommandWaitStatus;
use protocol::models::ThreadGoalUpdateGoal;
use protocol::models::ThreadGoalUpdateGoalStatus;
use protocol::protocol::InterAgentCommunication;
use protocol::protocol::InterAgentOperation as CoreInterAgentOperation;

pub(crate) fn thread_goal_from_update_goal(
    goal: &ThreadGoalUpdateGoal,
) -> crate::protocol::ThreadGoal {
    crate::protocol::ThreadGoal {
        thread_id: goal.thread_id.to_string(),
        objective: goal.objective.clone(),
        status: thread_goal_status_from_update_status(goal.status),
        token_budget: goal.token_budget,
        tokens_used: goal.tokens_used,
        time_used_seconds: goal.time_used_seconds,
        created_at: goal.created_at,
        updated_at: goal.updated_at,
    }
}

pub(crate) fn thread_goal_status_from_update_status(
    status: ThreadGoalUpdateGoalStatus,
) -> crate::protocol::ThreadGoalStatus {
    match status {
        ThreadGoalUpdateGoalStatus::Active => crate::protocol::ThreadGoalStatus::Active,
        ThreadGoalUpdateGoalStatus::Paused => crate::protocol::ThreadGoalStatus::Paused,
        ThreadGoalUpdateGoalStatus::BudgetLimited => {
            crate::protocol::ThreadGoalStatus::BudgetLimited
        }
        ThreadGoalUpdateGoalStatus::Complete => crate::protocol::ThreadGoalStatus::Complete,
    }
}

impl From<CoreCommandExecutionNotificationKind> for CommandExecutionNotificationKind {
    fn from(value: CoreCommandExecutionNotificationKind) -> Self {
        match value {
            CoreCommandExecutionNotificationKind::Output => Self::Output,
            CoreCommandExecutionNotificationKind::Exit => Self::Exit,
        }
    }
}

impl From<CoreCommandWaitStatus> for CommandWaitStatus {
    fn from(value: CoreCommandWaitStatus) -> Self {
        match value {
            CoreCommandWaitStatus::Running => Self::Running,
            CoreCommandWaitStatus::Completed => Self::Completed,
        }
    }
}

impl From<CoreCommandWaitNotificationKind> for CommandWaitNotificationKind {
    fn from(value: CoreCommandWaitNotificationKind) -> Self {
        match value {
            CoreCommandWaitNotificationKind::Output => Self::Output,
            CoreCommandWaitNotificationKind::Exit => Self::Exit,
        }
    }
}

#[doc(hidden)]
pub fn thread_item_from_inter_agent_communication(
    id: String,
    communication: InterAgentCommunication,
) -> ThreadItem {
    if matches!(
        communication.operation,
        CoreInterAgentOperation::ChildCompletion
    ) && let Some(mut status) = communication
        .lifecycle_status
        .clone()
        .map(CollabAgentState::from)
        .or_else(|| communication.status.clone().map(CollabAgentState::from))
    {
        status.path = Some(communication.author.to_string());
        status.agent_nickname = communication.agent_nickname.clone();
        status.agent_role = communication.agent_role.clone();
        return ThreadItem::CollabAgentStatusUpdate {
            id,
            sender_thread_id: communication
                .sender_thread_id
                .map(|value| value.to_string()),
            sender_path: communication.author.to_string(),
            recipient_thread_id: communication
                .recipient_thread_id
                .map(|value| value.to_string()),
            recipient_path: communication.recipient.to_string(),
            lifecycle_status: status,
        };
    }

    ThreadItem::CollabAgentMessage {
        id,
        operation: communication.operation.into(),
        sender_thread_id: communication
            .sender_thread_id
            .map(|value| value.to_string()),
        sender_path: communication.author.to_string(),
        recipient_thread_id: communication
            .recipient_thread_id
            .map(|value| value.to_string()),
        recipient_path: communication.recipient.to_string(),
        other_recipient_paths: communication
            .other_recipients
            .into_iter()
            .map(|path| path.to_string())
            .collect(),
        content: communication.content,
        content_parts: communication
            .content_parts
            .into_iter()
            .map(Into::into)
            .collect(),
        trigger_turn: communication.trigger_turn,
        created_at_ms: None,
    }
}

#[cfg(test)]
mod projection_tests {
    use super::*;
    use crate::protocol::ThreadLifecycleStatus;
    use crate::protocol::ThreadLifecycleWaitReason;
    use pretty_assertions::assert_eq;
    use protocol::AgentPath;
    use protocol::ThreadId;
    use protocol::protocol::AgentStatus;
    use protocol::protocol::InterAgentContentPart;

    #[test]
    fn child_completion_projection_preserves_agent_metadata() {
        let communication = InterAgentCommunication::new(
            AgentPath::try_from("/root/external").expect("agent path"),
            AgentPath::root(),
            Vec::new(),
            "done".into(),
            CoreInterAgentOperation::ChildCompletion,
        )
        .with_thread_ids(
            ThreadId::from_string("11111111-1111-1111-1111-111111111111".into())
                .expect("sender thread id"),
            ThreadId::from_string("22222222-2222-2222-2222-222222222222".into())
                .expect("recipient thread id"),
        )
        .with_status(AgentStatus::Completed(Some("done".into())))
        .with_agent_metadata(Some("claude_cli".into()), Some("claude_cli".into()));

        let item = thread_item_from_inter_agent_communication("item-1".into(), communication);

        assert_eq!(
            item,
            ThreadItem::CollabAgentStatusUpdate {
                id: "item-1".into(),
                sender_thread_id: Some("11111111-1111-1111-1111-111111111111".into()),
                sender_path: "/root/external".into(),
                recipient_thread_id: Some("22222222-2222-2222-2222-222222222222".into()),
                recipient_path: "/root".into(),
                lifecycle_status: CollabAgentState {
                    path: Some("/root/external".into()),
                    lifecycle_status: ThreadLifecycleStatus::completed(Some("done".into())),
                    message: Some("done".into()),
                    agent_nickname: Some("claude_cli".into()),
                    agent_role: Some("claude_cli".into()),
                },
            }
        );
    }

    #[test]
    fn child_notification_projection_prefers_lifecycle_status() {
        let communication = InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("agent path"),
            AgentPath::root(),
            Vec::new(),
            "waiting on child".into(),
            CoreInterAgentOperation::ChildCompletion,
        )
        .with_thread_ids(
            ThreadId::from_string("11111111-1111-1111-1111-111111111111".into())
                .expect("sender thread id"),
            ThreadId::from_string("22222222-2222-2222-2222-222222222222".into())
                .expect("recipient thread id"),
        )
        .with_status(AgentStatus::Completed(Some("done".into())))
        .with_lifecycle_status(ThreadLifecycleStatus::Waiting {
            reason: ThreadLifecycleWaitReason::Child,
        });

        let item = thread_item_from_inter_agent_communication("item-1".into(), communication);

        assert_eq!(
            item,
            ThreadItem::CollabAgentStatusUpdate {
                id: "item-1".into(),
                sender_thread_id: Some("11111111-1111-1111-1111-111111111111".into()),
                sender_path: "/root/worker".into(),
                recipient_thread_id: Some("22222222-2222-2222-2222-222222222222".into()),
                recipient_path: "/root".into(),
                lifecycle_status: CollabAgentState {
                    path: Some("/root/worker".into()),
                    lifecycle_status: ThreadLifecycleStatus::Waiting {
                        reason: ThreadLifecycleWaitReason::Child,
                    },
                    message: None,
                    agent_nickname: None,
                    agent_role: None,
                },
            }
        );
    }

    #[test]
    fn followup_projection_preserves_ordered_display_content() {
        let communication = InterAgentCommunication::new(
            AgentPath::try_from("/root/worker").expect("agent path"),
            AgentPath::root(),
            Vec::new(),
            "before\n[image:image-1]\nafter".into(),
            CoreInterAgentOperation::FollowupTask,
        )
        .with_content_parts(vec![
            InterAgentContentPart::Text {
                text: "before".into(),
            },
            InterAgentContentPart::ImageRef {
                attachment_id: "image-1".into(),
                image_url: Some("data:image/png;base64,cG5n".into()),
            },
            InterAgentContentPart::Text {
                text: "after".into(),
            },
        ]);

        let item = thread_item_from_inter_agent_communication("item-1".into(), communication);

        let ThreadItem::CollabAgentMessage { content_parts, .. } = item else {
            panic!("expected collab agent message");
        };
        assert_eq!(
            content_parts,
            vec![
                crate::protocol::InterAgentDisplayContentPart::Text {
                    text: "before".into(),
                },
                crate::protocol::InterAgentDisplayContentPart::ImageRef {
                    attachment_id: "image-1".into(),
                    image_url: Some("data:image/png;base64,cG5n".into()),
                },
                crate::protocol::InterAgentDisplayContentPart::Text {
                    text: "after".into(),
                },
            ]
        );
    }
}

#[doc(hidden)]
pub fn is_legacy_structured_assistant_message_text(text: &str) -> bool {
    let trimmed = text.trim();
    if is_wrapped_marker(trimmed, "<event_driven_tool>", "</event_driven_tool>")
        || is_wrapped_marker(trimmed, "<event_command>", "</event_command>")
        || is_wrapped_marker(
            trimmed,
            "<subagent_notification>",
            "</subagent_notification>",
        )
        || is_plain_inter_agent_communication_envelope(trimmed)
    {
        return true;
    }

    let Ok(value) = serde_json::from_str::<serde_json::Value>(trimmed) else {
        return false;
    };
    let Some(object) = value.as_object() else {
        return false;
    };
    is_inter_agent_communication_envelope(object)
        || is_command_execution_notification_envelope(object)
}

#[doc(hidden)]
pub fn is_legacy_structured_user_inputs(content: &[UserInput]) -> bool {
    let [
        UserInput::Text {
            text,
            text_elements,
        },
    ] = content
    else {
        return false;
    };

    text_elements.is_empty() && is_legacy_structured_assistant_message_text(text)
}

fn is_wrapped_marker(trimmed: &str, start_marker: &str, end_marker: &str) -> bool {
    trimmed.starts_with(start_marker) && trimmed.ends_with(end_marker)
}

fn is_plain_inter_agent_communication_envelope(trimmed: &str) -> bool {
    let mut lines = trimmed.lines();
    if lines.next() != Some("Inter-agent communication received.") {
        return false;
    }
    let Some(author) = lines.next().and_then(|line| line.strip_prefix("Author: ")) else {
        return false;
    };
    let Some(recipient) = lines
        .next()
        .and_then(|line| line.strip_prefix("Recipient: "))
    else {
        return false;
    };
    let Some(operation) = lines
        .next()
        .and_then(|line| line.strip_prefix("Operation: "))
    else {
        return false;
    };
    let mut saw_content = false;
    for line in lines {
        if line == "Content:" {
            saw_content = true;
            break;
        }
        if !(line.starts_with("Other recipients: ")
            || line.starts_with("Status: ")
            || line.starts_with("Lifecycle status: "))
        {
            return false;
        }
    }
    if !saw_content {
        return false;
    }

    author.starts_with('/')
        && recipient.starts_with('/')
        && matches!(
            operation,
            "unknown" | "spawn_agent" | "send_message" | "followup_task" | "child_completion"
        )
}

fn is_inter_agent_communication_envelope(
    object: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    matches!(object.get("author").and_then(serde_json::Value::as_str), Some(author) if author.starts_with('/'))
        && matches!(object.get("recipient").and_then(serde_json::Value::as_str), Some(recipient) if recipient.starts_with('/'))
        && object
            .get("content")
            .is_some_and(serde_json::Value::is_string)
        && object
            .get("other_recipients")
            .map_or(true, serde_json::Value::is_array)
        && [
            "content_parts",
            "trigger_turn",
            "sender_thread_id",
            "recipient_thread_id",
            "status",
            "lifecycle_status",
            "agent_nickname",
            "agent_role",
        ]
        .iter()
        .any(|key| object.contains_key(*key))
}

fn is_command_execution_notification_envelope(
    object: &serde_json::Map<String, serde_json::Value>,
) -> bool {
    matches!(
        object.get("type").and_then(serde_json::Value::as_str),
        Some("command_execution_notification")
    ) && object
        .get("command_item_id")
        .is_some_and(serde_json::Value::is_string)
        && matches!(
            object.get("kind").and_then(serde_json::Value::as_str),
            Some("output" | "exit")
        )
        && object
            .get("message")
            .is_some_and(serde_json::Value::is_string)
        && object
            .get("created_at_ms")
            .is_some_and(serde_json::Value::is_number)
        && object
            .get("output")
            .map_or(true, |value| value.is_null() || value.is_string())
        && object
            .get("exit_code")
            .map_or(true, |value| value.is_null() || value.is_number())
}

#[cfg(test)]
mod tests {
    use super::is_legacy_structured_assistant_message_text;

    #[test]
    fn legacy_structured_message_filter_handles_unknown_inter_agent_operations() {
        for operation in [
            serde_json::Value::Null,
            serde_json::Value::String("mysteryOperation".to_string()),
            serde_json::Value::Number(1.into()),
        ] {
            let message = serde_json::json!({
                "author": "/root/worker",
                "recipient": "/root",
                "content": "legacy message",
                "operation": operation,
                "content_parts": [],
                "trigger_turn": false,
            })
            .to_string();

            assert!(is_legacy_structured_assistant_message_text(&message));
        }
    }

    #[test]
    fn legacy_structured_message_filter_preserves_non_envelope_json() {
        let missing_envelope_fields = serde_json::json!({
            "author": "/root/worker",
            "recipient": "/root",
            "content": "plain assistant json",
            "operation": "sendMessage",
        })
        .to_string();
        assert!(!is_legacy_structured_assistant_message_text(
            &missing_envelope_fields
        ));

        let ordinary_tool_json = serde_json::json!({
            "tool": "process_exit_subscribe",
            "title": "Process exited",
            "text": "[Process exit subscription] Session 42 exited with code 0",
        })
        .to_string();
        assert!(!is_legacy_structured_assistant_message_text(
            &ordinary_tool_json
        ));
    }

    #[test]
    fn legacy_structured_message_filter_handles_nullable_inter_agent_envelope() {
        let message = serde_json::json!({
            "author": "/cp_http_api/frontend_taskstatus_fix_2",
            "recipient": "/cp_http_api",
            "other_recipients": [],
            "content": "typecheck is available ...",
            "content_parts": [],
            "operation": null,
            "trigger_turn": false,
            "sender_thread_id": null,
            "recipient_thread_id": null,
            "status": null,
            "lifecycle_status": null,
            "agent_nickname": null,
            "agent_role": null,
        })
        .to_string();

        assert!(is_legacy_structured_assistant_message_text(&message));
    }

    #[test]
    fn legacy_structured_message_filter_handles_plain_inter_agent_envelope() {
        let message = concat!(
            "Inter-agent communication received.\n",
            "Author: /cp_http_api/owner_infra\n",
            "Recipient: /cp_http_api\n",
            "Operation: followup_task\n",
            "Content:\n",
            "接口验证中间结果： 又收到了这样的raw message",
        );

        assert!(is_legacy_structured_assistant_message_text(message));
    }

    #[test]
    fn legacy_structured_message_filter_handles_plain_inter_agent_envelope_with_metadata() {
        let message = concat!(
            "Inter-agent communication received.\n",
            "Author: /cp_http_api/owner_infra\n",
            "Recipient: /cp_http_api\n",
            "Operation: child_completion\n",
            "Other recipients: /cp_http_api/reviewer\n",
            "Status: Completed(Some(\"done\"))\n",
            "Lifecycle status: Final { result: Completed { last_agent_message: Some(\"done\") } }\n",
            "Content:\n",
            "done",
        );

        assert!(is_legacy_structured_assistant_message_text(message));
    }

    #[test]
    fn legacy_structured_message_filter_preserves_plain_text_mentions() {
        let message = concat!(
            "The user reported this text in the UI:\n",
            "Inter-agent communication received.\n",
            "Author: /cp_http_api/owner_infra",
        );

        assert!(!is_legacy_structured_assistant_message_text(message));
    }

    #[test]
    fn legacy_structured_message_filter_preserves_malformed_plain_inter_agent_envelope() {
        let message = concat!(
            "Inter-agent communication received.\n",
            "Author: /cp_http_api/owner_infra\n",
            "Recipient: /cp_http_api\n",
            "Operation: followup_task\n",
            "Unexpected: still ordinary text\n",
            "Content:\n",
            "hello",
        );

        assert!(!is_legacy_structured_assistant_message_text(message));
    }

    #[test]
    fn legacy_structured_message_filter_handles_status_inter_agent_message_envelope() {
        let message = serde_json::json!({
            "author": "/cp_http_api/owner_infra",
            "recipient": "/cp_http_api",
            "other_recipients": [],
            "content": "status update",
            "content_parts": [],
            "operation": "message",
            "trigger_turn": false,
            "sender_thread_id": null,
            "recipient_thread_id": null,
            "status": {
                "in_progress": true
            },
            "lifecycle_status": null,
            "agent_nickname": null,
            "agent_role": null,
        })
        .to_string();

        assert!(is_legacy_structured_assistant_message_text(&message));
    }

    #[test]
    fn legacy_structured_message_filter_handles_command_execution_notification_envelope() {
        let message = serde_json::json!({
            "type": "command_execution_notification",
            "command_item_id": "call_OGVf4iCZPdZ19BGEqkwvD7UM",
            "kind": "exit",
            "message": "Command call_OGVf4iCZPdZ19BGEqkwvD7UM has exited with code 0.",
            "output": "cargo test: 3 passed, 206 filtered out (2 suites, 0.00s)\n",
            "exit_code": 0,
            "created_at_ms": 1787215776940_i64,
        })
        .to_string();

        assert!(is_legacy_structured_assistant_message_text(&message));
    }

    #[test]
    fn legacy_structured_message_filter_preserves_command_notification_like_json() {
        let documentation = serde_json::json!({
            "type": "command_execution_notification",
            "note": "this is documentation",
        })
        .to_string();
        assert!(!is_legacy_structured_assistant_message_text(&documentation));

        let invalid_kind = serde_json::json!({
            "type": "command_execution_notification",
            "command_item_id": "call_1",
            "kind": "documentation",
            "message": "documenting the shape",
            "created_at_ms": 1787215776940_i64,
        })
        .to_string();
        assert!(!is_legacy_structured_assistant_message_text(&invalid_kind));
    }
}
