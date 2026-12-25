use crate::protocol::CommandExecutionNotificationKind;
use crate::protocol::CommandWaitNotificationKind;
use crate::protocol::CommandWaitStatus;
use crate::protocol::DynamicToolCallStatus;
use crate::protocol::EventCommandEventKind;
use crate::protocol::HookPromptFragment;
use crate::protocol::InjectedContextSection;
use crate::protocol::McpToolCallError;
use crate::protocol::McpToolCallResult;
use crate::protocol::McpToolCallStatus;
use crate::protocol::PatchApplyStatus;
use crate::protocol::ThreadGoalUpdateAction;
use crate::protocol::ThreadGoalUpdateSource;
use crate::protocol::ThreadItem;
use crate::protocol::UserInput;
use crate::protocol::WebSearchAction;
use crate::protocol::assistant_message_thread_item;
use crate::protocol::item_builders::convert_patch_changes;
use crate::protocol::response_item_projection::is_legacy_structured_assistant_message_text;
use crate::protocol::response_item_projection::is_legacy_structured_user_inputs;
use crate::protocol::response_item_projection::thread_goal_from_update_goal;
use crate::protocol::response_item_projection::thread_goal_status_from_update_status;
use crate::protocol::response_item_projection::thread_item_from_inter_agent_communication;
use crate::protocol::user_input_from_core;
use protocol::items::AgentMessageContent as CoreAgentMessageContent;
use protocol::items::TurnItem as CoreTurnItem;
use protocol::models::ResponseItem;
use protocol::protocol::AgentMessageEvent;
use protocol::protocol::EventMsg;
use protocol::protocol::UserMessageEvent;

#[derive(Debug, Clone, PartialEq)]
pub enum ProjectedEventItem {
    Started {
        turn_id: String,
        item: ThreadItem,
        started_at_ms: i64,
    },
    Completed {
        turn_id: String,
        item: ThreadItem,
        completed_at_ms: i64,
    },
}

impl ProjectedEventItem {
    /// Preserve the same lifecycle facts carried by live item notifications
    /// when reducing an event into a historical tool item.
    pub fn into_history_item(self) -> (String, ThreadItem) {
        let (turn_id, mut item, started, completed) = match self {
            Self::Started {
                turn_id,
                item,
                started_at_ms,
            } => (turn_id, item, Some(started_at_ms), None),
            Self::Completed {
                turn_id,
                item,
                completed_at_ms,
            } => (turn_id, item, None, Some(completed_at_ms)),
        };
        match &mut item {
            ThreadItem::BuiltinToolCall {
                started_at_ms,
                completed_at_ms,
                ..
            }
            | ThreadItem::EventDrivenToolCall {
                started_at_ms,
                completed_at_ms,
                ..
            } => {
                *started_at_ms = started;
                *completed_at_ms = completed;
            }
            _ => {}
        }
        // Non-tool display items have no lifecycle pair, so record the moment
        // the projection first saw them (start time when replaying a start,
        // otherwise the completion time) as their own clock.
        item.set_created_at_ms_if_absent(started.or(completed));
        (turn_id, item)
    }
}

pub fn thread_item_from_legacy_user_message(
    event: &UserMessageEvent,
    id: impl FnOnce() -> String,
) -> Option<ThreadItem> {
    let mut content = Vec::new();
    for skill in &event.skills {
        content.push(UserInput::Skill {
            name: skill.name.clone(),
            path: skill.path.clone(),
        });
    }
    if !event.message.trim().is_empty() {
        content.push(UserInput::Text {
            text: event.message.clone(),
            text_elements: event
                .text_elements
                .iter()
                .cloned()
                .map(Into::into)
                .collect(),
        });
    }
    if let Some(images) = &event.images {
        for image in images {
            content.push(UserInput::Image { url: image.clone() });
        }
    }
    for path in &event.local_images {
        content.push(UserInput::LocalImage { path: path.clone() });
    }
    if is_legacy_structured_user_inputs(&content) {
        return None;
    }
    Some(ThreadItem::UserMessage {
        id: id(),
        content,
        model_input_provenance: None,
        created_at_ms: None,
    })
}

pub fn thread_item_from_legacy_agent_message(
    event: &AgentMessageEvent,
    id: impl FnOnce() -> String,
) -> Option<ThreadItem> {
    if is_legacy_structured_assistant_message_text(&event.message) {
        return None;
    }
    Some(assistant_message_thread_item(
        id(),
        event.message.clone(),
        event.phase.clone(),
        event.memory_citation.clone().map(Into::into),
    ))
}

/// Project display-capable runtime events to app-server thread items.
///
/// `EventMsg` is the runtime/UI event log. This adapter is intentionally at
/// the protocol edge: provider/model context continues to consume
/// `ResponseItem` directly, while live notifications and persisted thread
/// replay share this display projection.
pub fn project_event_msg_item(event: &EventMsg) -> Option<ProjectedEventItem> {
    project_event_msg_item_with_fallback_time(event, None)
}

pub fn project_event_msg_item_at(
    event: &EventMsg,
    fallback_lifecycle_at_ms: i64,
) -> Option<ProjectedEventItem> {
    project_event_msg_item_with_fallback_time(event, Some(fallback_lifecycle_at_ms))
}

fn project_event_msg_item_with_fallback_time(
    event: &EventMsg,
    fallback_lifecycle_at_ms: Option<i64>,
) -> Option<ProjectedEventItem> {
    match event {
        EventMsg::ItemStarted(event) => {
            let item = thread_item_from_turn_item(event.item.clone())?;
            Some(ProjectedEventItem::Started {
                turn_id: event.turn_id.clone(),
                item,
                started_at_ms: event.started_at_ms,
            })
        }
        EventMsg::ItemCompleted(event) => {
            let item = thread_item_from_turn_item(event.item.clone())?;
            Some(ProjectedEventItem::Completed {
                turn_id: event.turn_id.clone(),
                item,
                completed_at_ms: event.completed_at_ms,
            })
        }
        EventMsg::ResponseItemCompleted(event) => {
            match &event.item {
                ResponseItem::InterAgentCommunication {
                    id: Some(id),
                    communication,
                } => Some(ProjectedEventItem::Completed {
                    turn_id: event.turn_id.clone(),
                    item: thread_item_from_inter_agent_communication(
                        id.clone(),
                        communication.clone(),
                    ),
                    completed_at_ms: event.completed_at_ms,
                }),
                // Live MCP inputs are admitted as pending input and reach the
                // client through `ItemCompleted`; the response-item event only
                // needs a projection for replay parity.
                ResponseItem::McpInput { id, input } => Some(ProjectedEventItem::Completed {
                    turn_id: event.turn_id.clone(),
                    item: ThreadItem::McpInput {
                        id: id
                            .clone()
                            .unwrap_or_else(|| format!("mcp-input-{}", ::uuid::Uuid::new_v4())),
                        server_name: input.server_name.clone(),
                        source: input.source.clone(),
                        text: input.text.clone(),
                        attachments: input.attachments.clone(),
                        content: input.content.clone(),
                        created_at_ms: input.created_at_ms,
                    },
                    completed_at_ms: event.completed_at_ms,
                }),
                _ => None,
            }
        }
        EventMsg::CommandWaitStarted(event) => Some(ProjectedEventItem::Started {
            turn_id: event.turn_id.clone(),
            item: command_wait_thread_item(event),
            started_at_ms: event.lifecycle_at_ms,
        }),
        EventMsg::CommandWaitCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: command_wait_thread_item(event),
            completed_at_ms: event.lifecycle_at_ms,
        }),
        EventMsg::CommandWriteStdinCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::CommandWriteStdin {
                id: event.id.clone(),
                command_id: event.command_id.clone(),
                bytes_written: event.bytes_written,
                contains_newline: event.contains_newline,
                created_at_ms: event.created_at_ms,
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::CodeModeCellNotificationCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::CodeModeCellNotification {
                id: event.id.clone(),
                origin_turn_id: event.origin_turn_id.clone(),
                origin_call_id: event.origin_call_id.clone(),
                cell_id: event.cell_id.clone(),
                status: event.status,
                content: event.content.clone(),
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::CommandExecutionNotificationCompleted(event) => {
            Some(ProjectedEventItem::Completed {
                turn_id: event.turn_id.clone(),
                item: ThreadItem::CommandExecutionNotification {
                    id: event.id.clone(),
                    command_item_id: event.command_item_id.clone(),
                    kind: CommandExecutionNotificationKind::from(event.kind),
                    message: event.message.clone(),
                    output: event.output.clone(),
                    exit_code: event.exit_code,
                    created_at_ms: event.created_at_ms,
                },
                completed_at_ms: event.completed_at_ms,
            })
        }
        EventMsg::BuiltinToolCallStarted(event) => Some(ProjectedEventItem::Started {
            turn_id: event.turn_id.clone(),
            item: builtin_tool_call_thread_item(event),
            started_at_ms: event.lifecycle_at_ms,
        }),
        EventMsg::BuiltinToolCallCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: builtin_tool_call_thread_item(event),
            completed_at_ms: event.lifecycle_at_ms,
        }),
        EventMsg::WorkflowRunProgressCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::WorkflowRunProgress {
                id: event.id.clone(),
                event: event.event.clone().into(),
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::EventCommandEventCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::EventCommandEvent {
                id: event.id.clone(),
                subscription_id: event.event.subscription_id.clone(),
                kind: EventCommandEventKind::from(event.event.kind.clone()),
                label: event.event.label.clone(),
                command: event.event.command.clone(),
                cwd: event.event.cwd.clone(),
                line: event.event.line.clone(),
                sequence: event.event.sequence,
                exit_code: event.event.exit_code,
                signal: event.event.signal.clone(),
                message: event.event.message.clone(),
                truncated: event.event.truncated,
                created_at: event.event.created_at,
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::EventDrivenToolCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::EventDrivenTool {
                id: event.id.clone(),
                tool: event.trigger.tool.clone(),
                title: event.trigger.title.clone(),
                text: event.trigger.text.clone(),
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::InterAgentCommunicationCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: thread_item_from_inter_agent_communication(
                event.id.clone(),
                event.communication.clone(),
            ),
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::ThreadGoalUpdateCompleted(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::ThreadGoalUpdate {
                id: event.id.clone(),
                goal: thread_goal_from_update_goal(&event.goal),
                action: ThreadGoalUpdateAction::from(event.action),
                source: ThreadGoalUpdateSource::from(event.source),
                previous_status: event
                    .previous_status
                    .map(thread_goal_status_from_update_status),
            },
            completed_at_ms: event.completed_at_ms,
        }),
        EventMsg::ClientRecovery(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.activation_id.clone(),
            item: ThreadItem::ClientRecovery {
                id: event.recovery_id.clone(),
                activation_id: event.activation_id.clone(),
                release_id: event.release_id.clone(),
                reason: event.reason.clone(),
                occurred_at: event.occurred_at.clone(),
                fallback_release_id: event.fallback_release_id.clone(),
            },
            completed_at_ms: match chrono::DateTime::parse_from_rfc3339(&event.occurred_at) {
                Ok(occurred_at) => occurred_at.timestamp_millis(),
                Err(err) => {
                    tracing::warn!(
                        recovery_id = %event.recovery_id,
                        occurred_at = %event.occurred_at,
                        "client recovery event has an invalid occurred_at timestamp: {err}"
                    );
                    fallback_lifecycle_at_ms?
                }
            },
        }),
        EventMsg::ModelStreamRecovery(event) => Some(ProjectedEventItem::Completed {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::ModelStreamRecovery {
                id: event.recovery_id.clone(),
                committed_item_count: event.committed_item_count,
                reason: event.reason.clone(),
                occurred_at_ms: event.occurred_at_ms,
            },
            completed_at_ms: event.occurred_at_ms,
        }),
        EventMsg::ImageGenerationBegin(event) => Some(ProjectedEventItem::Started {
            turn_id: event.turn_id.clone(),
            item: ThreadItem::ImageGeneration {
                id: event.call_id.clone(),
                status: "inProgress".to_string(),
                arguments: event.arguments.clone(),
                revised_prompt: None,
                result: String::new(),
                saved_path: None,
                image_url: None,
            },
            started_at_ms: fallback_lifecycle_at_ms?,
        }),
        EventMsg::ImageGenerationEnd(event) => Some(ProjectedEventItem::Completed {
            turn_id: String::new(),
            item: ThreadItem::ImageGeneration {
                id: event.call_id.clone(),
                status: event.status.clone(),
                arguments: event.arguments.clone(),
                revised_prompt: event.revised_prompt.clone(),
                result: event.result.clone(),
                saved_path: event.saved_path.clone(),
                image_url: event.image_url.clone(),
            },
            completed_at_ms: fallback_lifecycle_at_ms?,
        }),
        _ => None,
    }
}

fn thread_item_from_turn_item(value: CoreTurnItem) -> Option<ThreadItem> {
    match value {
        CoreTurnItem::UserMessage(user) => {
            let content = user
                .content
                .into_iter()
                .filter_map(|input| {
                    let projected = user_input_from_core(input);
                    if projected.is_none() {
                        tracing::warn!(
                            "dropping user input variant not modeled by app-server protocol"
                        );
                    }
                    projected
                })
                .collect::<Vec<_>>();
            if is_legacy_structured_user_inputs(&content) {
                return None;
            }
            Some(ThreadItem::UserMessage {
                id: user.id,
                content,
                model_input_provenance: user.model_input_provenance,
                created_at_ms: None,
            })
        }
        CoreTurnItem::HookPrompt(hook_prompt) => Some(ThreadItem::HookPrompt {
            id: hook_prompt.id,
            fragments: hook_prompt
                .fragments
                .into_iter()
                .map(HookPromptFragment::from)
                .collect(),
        }),
        CoreTurnItem::InjectedContext(context) => Some(ThreadItem::InjectedContext {
            id: context.id,
            kind: context.kind,
            injection_reason: context.injection_reason,
            title: context.title,
            preview: context.preview,
            sections: context
                .sections
                .into_iter()
                .map(|section| InjectedContextSection {
                    id: section.id,
                    kind: section.kind,
                    channel: section.channel,
                    placement: section.placement,
                    order: section.order,
                    label: section.label,
                    text: section.text,
                    structured: section.structured,
                })
                .collect(),
        }),
        CoreTurnItem::AgentMessage(agent) => {
            let text = agent
                .content
                .into_iter()
                .map(|entry| match entry {
                    CoreAgentMessageContent::Text { text } => text,
                })
                .collect::<String>();
            if is_legacy_structured_assistant_message_text(&text) {
                return None;
            }
            Some(assistant_message_thread_item(
                agent.id,
                text,
                agent.phase,
                agent.memory_citation.map(Into::into),
            ))
        }
        CoreTurnItem::EventDrivenTool(event_driven_tool) => Some(ThreadItem::EventDrivenTool {
            id: event_driven_tool.id,
            tool: event_driven_tool.tool,
            title: event_driven_tool.title,
            text: event_driven_tool.text,
        }),
        CoreTurnItem::EventCommandEvent(event_command) => Some(ThreadItem::EventCommandEvent {
            id: event_command.id,
            subscription_id: event_command.event.subscription_id,
            kind: event_command.event.kind.into(),
            label: event_command.event.label,
            command: event_command.event.command,
            cwd: event_command.event.cwd,
            line: event_command.event.line,
            sequence: event_command.event.sequence,
            exit_code: event_command.event.exit_code,
            signal: event_command.event.signal,
            message: event_command.event.message,
            truncated: event_command.event.truncated,
            created_at: event_command.event.created_at,
        }),
        CoreTurnItem::CollabAgentMessage(collab) => Some(
            thread_item_from_inter_agent_communication(collab.id, collab.communication),
        ),
        // Retired artifacts never reach a client projection.
        CoreTurnItem::Skipped => None,
        CoreTurnItem::Plan(plan) => Some(ThreadItem::Plan {
            id: plan.id,
            text: plan.text,
        }),
        CoreTurnItem::Reasoning(reasoning) => Some(ThreadItem::Reasoning {
            id: reasoning.id,
            summary: reasoning.summary_text,
            content: reasoning.raw_content,
            created_at_ms: None,
        }),
        CoreTurnItem::WebSearch(search) => Some(ThreadItem::WebSearch {
            id: search.id,
            query: search.query,
            action: Some(WebSearchAction::from(search.action)),
        }),
        CoreTurnItem::ImageView(image) => Some(ThreadItem::ImageView {
            id: image.id,
            path: image.path,
        }),
        CoreTurnItem::ImageGeneration(image) => Some(ThreadItem::ImageGeneration {
            id: image.id,
            status: image.status,
            arguments: serde_json::Value::Null,
            revised_prompt: image.revised_prompt,
            result: image.result,
            saved_path: image.saved_path,
            image_url: None,
        }),
        CoreTurnItem::FileChange(file_change) => Some(ThreadItem::FileChange {
            id: file_change.id,
            changes: convert_patch_changes(&file_change.changes),
            status: file_change
                .status
                .as_ref()
                .map(PatchApplyStatus::from)
                .unwrap_or(PatchApplyStatus::InProgress),
            created_at_ms: None,
        }),
        CoreTurnItem::McpToolCall(mcp) => {
            let duration_ms = mcp
                .duration
                .and_then(|duration| i64::try_from(duration.as_millis()).ok());

            Some(ThreadItem::McpToolCall {
                id: mcp.id,
                server: mcp.server,
                tool: mcp.tool,
                status: McpToolCallStatus::from(mcp.status),
                arguments: mcp.arguments,
                mcp_app_resource_uri: mcp.mcp_app_resource_uri,
                result: mcp.result.map(McpToolCallResult::from).map(Box::new),
                error: mcp.error.map(McpToolCallError::from),
                duration_ms,
                created_at_ms: None,
            })
        }
        CoreTurnItem::McpInput(input) => Some(ThreadItem::McpInput {
            id: input.id,
            server_name: input.server_name,
            source: input.source,
            text: input.text,
            attachments: input.attachments,
            content: input.content,
            created_at_ms: input.created_at_ms,
        }),
        CoreTurnItem::ContextCompaction(compaction) => Some(ThreadItem::ContextCompaction {
            id: compaction.id,
            summary: compaction.summary,
            created_at_ms: None,
        }),
    }
}

fn command_wait_thread_item(event: &protocol::protocol::CommandWaitDisplayEvent) -> ThreadItem {
    ThreadItem::CommandWait {
        id: event.id.clone(),
        command_id: event.command_id.clone(),
        status: CommandWaitStatus::from(event.status),
        notification: event.notification.map(CommandWaitNotificationKind::from),
        exit_code: event.exit_code,
        wall_time_seconds: event.wall_time_seconds,
        wait_timeout_ms: event.wait_timeout_ms,
        created_at_ms: event.created_at_ms,
    }
}

fn builtin_tool_call_thread_item(
    event: &protocol::protocol::BuiltinToolCallDisplayEvent,
) -> ThreadItem {
    ThreadItem::BuiltinToolCall {
        id: event.id.clone(),
        started_at_ms: None,
        completed_at_ms: None,
        tool: event.tool.clone(),
        arguments: event.arguments.clone(),
        status: match event.status {
            protocol::protocol::BuiltinToolCallStatus::InProgress => {
                DynamicToolCallStatus::InProgress
            }
            protocol::protocol::BuiltinToolCallStatus::Completed => {
                DynamicToolCallStatus::Completed
            }
            protocol::protocol::BuiltinToolCallStatus::Failed => DynamicToolCallStatus::Failed,
        },
        output: event.output.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::CommandWaitNotificationKind;
    use crate::protocol::CommandWaitStatus;
    use pretty_assertions::assert_eq;
    use protocol::ThreadId;
    use protocol::items::TurnItem;
    use protocol::items::UserMessageItem;
    use protocol::models::WorkflowRunProgressEvent;
    use protocol::models::WorkflowRunProgressKind;
    use protocol::protocol::CommandExecutionNotificationDisplayEvent;
    use protocol::protocol::CommandWaitDisplayEvent;
    use protocol::protocol::CommandWriteStdinDisplayEvent;
    use protocol::protocol::ImageGenerationBeginEvent;
    use protocol::protocol::ImageGenerationEndEvent;
    use protocol::protocol::ItemCompletedEvent;
    use protocol::protocol::UserMessageSkill;
    use protocol::protocol::WorkflowRunProgressDisplayEvent;
    use std::cell::Cell;
    use std::path::PathBuf;

    #[test]
    fn browser_annotation_survives_live_projection_and_reload_round_trip() {
        let annotation = protocol::user_input::UserInput::ConversationAnnotation {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-1".to_string(),
            source: protocol::user_input::ConversationAnnotationSource::BrowserDom {
                annotation_session_id: "session-1".to_string(),
                browser_tab_id: "tab-1".to_string(),
                page_url: "https://example.com/dashboard".to_string(),
                page_title: "Dashboard".to_string(),
            },
            comment: "Make the range configurable.".to_string(),
            selections: vec![
                protocol::user_input::ConversationAnnotationSelection::BrowserDom {
                    id: "selection-1".to_string(),
                    summary: "Conversion chart".to_string(),
                    selector_hint: "section#conversion.chart".to_string(),
                    role: Some("region".to_string()),
                },
            ],
        };
        let projected = project_event_msg_item(&EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".to_string(),
            item: TurnItem::UserMessage(UserMessageItem {
                id: "user-1".to_string(),
                content: vec![annotation],
                model_input_provenance: Some(protocol::items::ModelInputProvenance {
                    segments: vec![protocol::items::ModelInputProvenanceSegment {
                        source_input_index: 0,
                        content: vec![protocol::models::ContentItem::InputText {
                            text: "canonical provider annotation input".to_string(),
                        }],
                    }],
                }),
            }),
            completed_at_ms: 10,
        }))
        .expect("browser annotation should project");
        let item = match projected {
            ProjectedEventItem::Completed { item, .. } => item,
            other => panic!("unexpected projection: {other:?}"),
        };
        let encoded = serde_json::to_value(&item).expect("serialize projected item");
        let annotation_wire = &encoded["content"][0];
        assert_eq!(annotation_wire["destinationThreadId"], "thread-1");
        assert_eq!(annotation_wire.get("destination_thread_id"), None);
        assert_eq!(
            encoded["modelInputProvenance"]["segments"][0]["content"][0]["text"],
            "canonical provider annotation input"
        );
        let restored: ThreadItem = serde_json::from_value(encoded).expect("restore projected item");

        assert_eq!(restored, item);
        assert!(matches!(
            restored,
            ThreadItem::UserMessage { content, .. }
                if matches!(content.as_slice(), [UserInput::ConversationAnnotation {
                    destination_thread_id,
                    source: protocol::user_input::ConversationAnnotationSource::BrowserDom { page_title, .. },
                    ..
                }] if page_title == "Dashboard" && destination_thread_id == "thread-1")
        ));
    }

    #[test]
    fn app_dom_annotation_survives_live_projection_and_reload_round_trip() {
        let annotation = protocol::user_input::UserInput::ConversationAnnotation {
            id: "annotation-1".to_string(),
            destination_thread_id: "thread-1".to_string(),
            source: protocol::user_input::ConversationAnnotationSource::AppDom {
                surface: "morpheus_app".to_string(),
            },
            selections: vec![
                protocol::user_input::ConversationAnnotationSelection::AppDom {
                    id: "selection-1".to_string(),
                    ordinal: 1,
                    summary: "First target".to_string(),
                    comment: "First comment.".to_string(),
                    descriptor: protocol::user_input::AppDomAnnotationDescriptor {
                        surface: "morpheus_app".to_string(),
                        region: "conversation".to_string(),
                        tag: "article".to_string(),
                        role: Some("article".to_string()),
                        label: Some("First target".to_string()),
                        text_excerpt: None,
                        ancestry_hints: vec!["main[role=main".to_string()],
                    },
                },
                protocol::user_input::ConversationAnnotationSelection::AppDom {
                    id: "selection-3".to_string(),
                    ordinal: 3,
                    summary: "Third target".to_string(),
                    comment: "Third comment.".to_string(),
                    descriptor: protocol::user_input::AppDomAnnotationDescriptor {
                        surface: "morpheus_app".to_string(),
                        region: "conversation".to_string(),
                        tag: "article".to_string(),
                        role: Some("article".to_string()),
                        label: Some("Third target".to_string()),
                        text_excerpt: None,
                        ancestry_hints: vec!["main[role=main".to_string()],
                    },
                },
                protocol::user_input::ConversationAnnotationSelection::AppDom {
                    id: "selection-4".to_string(),
                    ordinal: 4,
                    summary: "Fourth target".to_string(),
                    comment: "Fourth comment.".to_string(),
                    descriptor: protocol::user_input::AppDomAnnotationDescriptor {
                        surface: "morpheus_app".to_string(),
                        region: "conversation".to_string(),
                        tag: "article".to_string(),
                        role: Some("article".to_string()),
                        label: Some("Fourth target".to_string()),
                        text_excerpt: None,
                        ancestry_hints: vec!["main[role=main".to_string()],
                    },
                },
            ],
            comment: "App annotation comments.".to_string(),
        };
        let projected = project_event_msg_item(&EventMsg::ItemCompleted(ItemCompletedEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".to_string(),
            item: TurnItem::UserMessage(UserMessageItem {
                id: "user-1".to_string(),
                content: vec![annotation],
                model_input_provenance: None,
            }),
            completed_at_ms: 10,
        }))
        .expect("App annotation should project");
        let item = match projected {
            ProjectedEventItem::Completed { item, .. } => item,
            other => panic!("unexpected projection: {other:?}"),
        };
        let encoded = serde_json::to_value(&item).expect("serialize projected item");
        let restored: ThreadItem = serde_json::from_value(encoded).expect("restore projected item");

        assert_eq!(restored, item);
        assert!(matches!(
            restored,
            ThreadItem::UserMessage { content, .. }
                if matches!(content.as_slice(), [UserInput::ConversationAnnotation {
                    id,
                    source: protocol::user_input::ConversationAnnotationSource::AppDom { .. },
                    selections,
                    ..
                }] if id == "annotation-1"
                    && matches!(selections.as_slice(), [
                        protocol::user_input::ConversationAnnotationSelection::AppDom {
                            ordinal: 1,
                            comment: first_comment,
                            ..
                        },
                        protocol::user_input::ConversationAnnotationSelection::AppDom {
                            ordinal: 3,
                            comment: third_comment,
                            ..
                        },
                        protocol::user_input::ConversationAnnotationSelection::AppDom {
                            ordinal: 4,
                            comment: fourth_comment,
                            ..
                        }
                    ] if first_comment == "First comment."
                        && third_comment == "Third comment."
                        && fourth_comment == "Fourth comment."))
        ));
    }

    #[test]
    fn legacy_user_message_projection_preserves_payload() {
        let event = UserMessageEvent {
            message: "hello".to_string(),
            images: Some(vec!["https://example.com/image.png".to_string()]),
            local_images: vec![PathBuf::from("/tmp/local.png")],
            skills: vec![UserMessageSkill {
                name: "review".to_string(),
                path: PathBuf::from("/skills/review"),
            }],
            text_elements: Vec::new(),
        };

        assert_eq!(
            thread_item_from_legacy_user_message(&event, || "user-1".to_string()),
            Some(ThreadItem::UserMessage {
                id: "user-1".to_string(),
                content: vec![
                    UserInput::Skill {
                        name: "review".to_string(),
                        path: PathBuf::from("/skills/review"),
                    },
                    UserInput::Text {
                        text: "hello".to_string(),
                        text_elements: Vec::new(),
                    },
                    UserInput::Image {
                        url: "https://example.com/image.png".to_string(),
                    },
                    UserInput::LocalImage {
                        path: PathBuf::from("/tmp/local.png"),
                    },
                ],

                model_input_provenance: None,
                created_at_ms: None,
            }),
        );
    }

    #[test]
    fn legacy_user_message_projection_suppresses_structured_envelope() {
        let event = UserMessageEvent {
            message: concat!(
                "Inter-agent communication received.\n",
                "Author: /self/owner_dev_3\n",
                "Recipient: /self\n",
                "Operation: child_completion\n",
                "Status: Completed(Some(\"done\"))\n",
                "Content:\n",
                "The child completed successfully."
            )
            .to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        };

        assert_eq!(
            thread_item_from_legacy_user_message(&event, || "user-1".to_string()),
            None,
        );
    }

    #[test]
    fn legacy_agent_message_projection_suppresses_structured_and_preserves_ordinary_json() {
        let structured = AgentMessageEvent {
            message: serde_json::json!({
                "author": "/root/worker",
                "recipient": "/root",
                "other_recipients": [],
                "content": "legacy message",
                "content_parts": [],
                "operation": "childCompletion",
                "trigger_turn": false,
            })
            .to_string(),
            phase: None,
            memory_citation: None,
        };
        let generated_id = Cell::new(false);
        assert_eq!(
            thread_item_from_legacy_agent_message(&structured, || {
                generated_id.set(true);
                "agent-1".to_string()
            }),
            None,
        );
        assert!(!generated_id.get());

        let ordinary = AgentMessageEvent {
            message: serde_json::json!({
                "content": "ordinary assistant JSON",
                "status": { "completed": "done" },
            })
            .to_string(),
            phase: None,
            memory_citation: None,
        };
        assert!(matches!(
            thread_item_from_legacy_agent_message(&ordinary, || "agent-1".to_string()),
            Some(ThreadItem::AgentMessage { id, text, .. })
                if id == "agent-1" && text == ordinary.message
        ));
    }

    #[test]
    fn legacy_agent_message_projection_preserves_live_empty_message_behavior() {
        let event = AgentMessageEvent {
            message: String::new(),
            phase: None,
            memory_citation: None,
        };

        assert_eq!(
            thread_item_from_legacy_agent_message(&event, || "agent-1".to_string()),
            Some(ThreadItem::AgentMessage {
                id: "agent-1".to_string(),
                text: String::new(),
                phase: None,
                memory_citation: None,
                created_at_ms: None,
            }),
        );
    }

    #[test]
    fn command_wait_completed_projects_without_response_item() {
        let event = EventMsg::CommandWaitCompleted(CommandWaitDisplayEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".to_string(),
            id: "wait-1".to_string(),
            command_id: "cmd-1".to_string(),
            status: protocol::models::CommandWaitStatus::Completed,
            notification: Some(protocol::models::CommandWaitNotificationKind::Exit),
            exit_code: Some(0),
            wall_time_seconds: 1.25,
            wait_timeout_ms: 250,
            created_at_ms: 1234,
            lifecycle_at_ms: 5678,
        });

        assert_eq!(
            project_event_msg_item(&event),
            Some(ProjectedEventItem::Completed {
                turn_id: "turn-1".to_string(),
                item: ThreadItem::CommandWait {
                    id: "wait-1".to_string(),
                    command_id: "cmd-1".to_string(),
                    status: CommandWaitStatus::Completed,
                    notification: Some(CommandWaitNotificationKind::Exit),
                    exit_code: Some(0),
                    wall_time_seconds: 1.25,
                    wait_timeout_ms: 250,
                    created_at_ms: 1234,
                },
                completed_at_ms: 5678,
            }),
        );
    }

    #[test]
    fn command_write_stdin_completed_projects_without_response_item() {
        let event = EventMsg::CommandWriteStdinCompleted(CommandWriteStdinDisplayEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".to_string(),
            id: "stdin-1".to_string(),
            command_id: "cmd-1".to_string(),
            bytes_written: 6,
            contains_newline: true,
            created_at_ms: 1234,
            completed_at_ms: 5678,
        });

        assert_eq!(
            project_event_msg_item(&event),
            Some(ProjectedEventItem::Completed {
                turn_id: "turn-1".to_string(),
                item: ThreadItem::CommandWriteStdin {
                    id: "stdin-1".to_string(),
                    command_id: "cmd-1".to_string(),
                    bytes_written: 6,
                    contains_newline: true,
                    created_at_ms: 1234,
                },
                completed_at_ms: 5678,
            }),
        );
    }

    #[test]
    fn command_notification_completed_projects_without_response_item() {
        let event = EventMsg::CommandExecutionNotificationCompleted(
            CommandExecutionNotificationDisplayEvent {
                thread_id: ThreadId::new(),
                turn_id: "turn-1".to_string(),
                id: "notify-1".to_string(),
                command_item_id: "cmd-item-1".to_string(),
                kind: protocol::models::CommandExecutionNotificationKind::Exit,
                message: "Command exited".to_string(),
                output: Some("done".to_string()),
                exit_code: Some(0),
                created_at_ms: 1234,
                completed_at_ms: 5678,
            },
        );

        assert_eq!(
            project_event_msg_item(&event),
            Some(ProjectedEventItem::Completed {
                turn_id: "turn-1".to_string(),
                item: ThreadItem::CommandExecutionNotification {
                    id: "notify-1".to_string(),
                    command_item_id: "cmd-item-1".to_string(),
                    kind: crate::protocol::CommandExecutionNotificationKind::Exit,
                    message: "Command exited".to_string(),
                    output: Some("done".to_string()),
                    exit_code: Some(0),
                    created_at_ms: 1234,
                },
                completed_at_ms: 5678,
            }),
        );
    }

    #[test]
    fn workflow_progress_completed_projects_without_response_item() {
        let progress = WorkflowRunProgressEvent {
            run_id: "run-1".to_string(),
            workflow_id: "feature-dev".to_string(),
            status: serde_json::json!({"state": "completed"}),
            runner_status: "completed".to_string(),
            kind: WorkflowRunProgressKind::Completed,
            message: "done".to_string(),
            updated_at: 1234,
        };
        let event = EventMsg::WorkflowRunProgressCompleted(WorkflowRunProgressDisplayEvent {
            thread_id: ThreadId::new(),
            turn_id: "turn-1".to_string(),
            id: "workflow-1".to_string(),
            event: progress.clone(),
            completed_at_ms: 5678,
        });

        assert_eq!(
            project_event_msg_item(&event),
            Some(ProjectedEventItem::Completed {
                turn_id: "turn-1".to_string(),
                item: ThreadItem::WorkflowRunProgress {
                    id: "workflow-1".to_string(),
                    event: progress.into(),
                },
                completed_at_ms: 5678,
            }),
        );
    }

    #[test]
    fn image_generation_begin_and_end_project_with_safe_arguments_and_result() {
        let arguments = serde_json::json!({
            "prompt": "A lighthouse at dusk",
            "num_last_images_to_include": 1
        });
        let begin = EventMsg::ImageGenerationBegin(ImageGenerationBeginEvent {
            call_id: "image-call-1".to_string(),
            turn_id: "turn-1".to_string(),
            arguments: arguments.clone(),
        });
        assert_eq!(
            project_event_msg_item_at(&begin, 1_234),
            Some(ProjectedEventItem::Started {
                turn_id: "turn-1".to_string(),
                item: ThreadItem::ImageGeneration {
                    id: "image-call-1".to_string(),
                    status: "inProgress".to_string(),
                    arguments: arguments.clone(),
                    revised_prompt: None,
                    result: String::new(),
                    saved_path: None,
                    image_url: None,
                },
                started_at_ms: 1_234,
            }),
        );

        let end = EventMsg::ImageGenerationEnd(ImageGenerationEndEvent {
            call_id: "image-call-1".to_string(),
            status: "completed".to_string(),
            arguments: arguments.clone(),
            revised_prompt: Some("A lighthouse at blue hour".to_string()),
            result: "Generated image attachment_id=image-1".to_string(),
            saved_path: None,
            image_url: Some("data:image/png;base64,cG5n".to_string()),
        });
        assert_eq!(
            project_event_msg_item_at(&end, 5_678),
            Some(ProjectedEventItem::Completed {
                turn_id: String::new(),
                item: ThreadItem::ImageGeneration {
                    id: "image-call-1".to_string(),
                    status: "completed".to_string(),
                    arguments,
                    revised_prompt: Some("A lighthouse at blue hour".to_string()),
                    result: "Generated image attachment_id=image-1".to_string(),
                    saved_path: None,
                    image_url: Some("data:image/png;base64,cG5n".to_string()),
                },
                completed_at_ms: 5_678,
            }),
        );
    }

    #[test]
    fn image_generation_projection_requires_a_live_fallback_timestamp() {
        let event = EventMsg::ImageGenerationBegin(ImageGenerationBeginEvent {
            call_id: "image-call-1".to_string(),
            turn_id: "turn-1".to_string(),
            arguments: serde_json::json!({"prompt": "safe"}),
        });

        assert_eq!(project_event_msg_item(&event), None);
    }

    #[test]
    fn client_recovery_with_invalid_timestamp_falls_back_to_lifecycle_time() {
        let event = EventMsg::ClientRecovery(protocol::protocol::ClientRecoveryEvent {
            recovery_id: "recovery-1".to_string(),
            activation_id: "activation-1".to_string(),
            release_id: "release-2".to_string(),
            reason: "health check failed".to_string(),
            occurred_at: "not-a-timestamp".to_string(),
            fallback_release_id: None,
        });

        assert_eq!(
            project_event_msg_item_at(&event, 4_321),
            Some(ProjectedEventItem::Completed {
                turn_id: "activation-1".to_string(),
                item: ThreadItem::ClientRecovery {
                    id: "recovery-1".to_string(),
                    activation_id: "activation-1".to_string(),
                    release_id: "release-2".to_string(),
                    reason: "health check failed".to_string(),
                    occurred_at: "not-a-timestamp".to_string(),
                    fallback_release_id: None,
                },
                completed_at_ms: 4_321,
            }),
        );
    }
}
