use super::AgentMessageContent;
use super::AgentMessageItem;
use super::ContextCompactionItem;
use super::FileChangeItem;
use super::ImageGenerationItem;
use super::McpToolCallItem;
use super::ReasoningItem;
use super::TurnItem;
use super::UserMessageItem;
use super::WebSearchItem;
use crate::mcp::CallToolResult;
use crate::protocol::AgentMessageEvent;
use crate::protocol::AgentReasoningEvent;
use crate::protocol::AgentReasoningRawContentEvent;
use crate::protocol::ContextCompactedEvent;
use crate::protocol::EventMsg;
use crate::protocol::ImageGenerationEndEvent;
use crate::protocol::McpInvocation;
use crate::protocol::McpToolCallBeginEvent;
use crate::protocol::McpToolCallEndEvent;
use crate::protocol::PatchApplyBeginEvent;
use crate::protocol::PatchApplyEndEvent;
use crate::protocol::PatchApplyStatus;
use crate::protocol::UserMessageEvent;
use crate::protocol::UserMessageSkill;
use crate::protocol::ViewImageToolCallEvent;
use crate::protocol::WebSearchEndEvent;
use crate::user_input::ByteRange;
use crate::user_input::TextElement;
use crate::user_input::UserInput;

const USER_MESSAGE_TEXT_SEPARATOR: &str = "\n";

impl ContextCompactionItem {
    pub fn new() -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            summary: None,
            replacement_history: Vec::new(),
        }
    }

    pub fn as_legacy_event(&self) -> EventMsg {
        EventMsg::ContextCompacted(ContextCompactedEvent {})
    }
}

impl Default for ContextCompactionItem {
    fn default() -> Self {
        Self::new()
    }
}

impl UserMessageItem {
    pub fn new(content: &[UserInput]) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            content: content.to_vec(),
            model_input_provenance: None,
        }
    }

    pub fn with_model_input_provenance(
        content: &[UserInput],
        model_input_provenance: crate::items::ModelInputProvenance,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            content: content.to_vec(),
            model_input_provenance: Some(model_input_provenance),
        }
    }

    pub fn as_legacy_event(&self) -> EventMsg {
        EventMsg::UserMessage(UserMessageEvent {
            message: self.message(),
            images: Some(self.image_urls()),
            local_images: self.local_image_paths(),
            skills: self.skills(),
            text_elements: self.text_elements(),
        })
    }

    pub fn message(&self) -> String {
        self.content
            .iter()
            .filter_map(|input| match input {
                UserInput::Text { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<String>>()
            .join(USER_MESSAGE_TEXT_SEPARATOR)
    }

    pub fn text_elements(&self) -> Vec<TextElement> {
        let mut out = Vec::new();
        let mut offset = 0usize;
        let mut saw_text = false;
        for input in &self.content {
            if let UserInput::Text {
                text,
                text_elements,
            } = input
            {
                if saw_text {
                    offset += USER_MESSAGE_TEXT_SEPARATOR.len();
                }
                for elem in text_elements {
                    let byte_range = ByteRange {
                        start: offset + elem.byte_range.start,
                        end: offset + elem.byte_range.end,
                    };
                    out.push(TextElement::new(
                        byte_range,
                        elem.placeholder(text).map(str::to_string),
                    ));
                }
                offset += text.len();
                saw_text = true;
            }
        }
        out
    }

    pub fn image_urls(&self) -> Vec<String> {
        self.content
            .iter()
            .filter_map(|c| match c {
                UserInput::Image { image_url, .. } => Some(image_url.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn local_image_paths(&self) -> Vec<std::path::PathBuf> {
        self.content
            .iter()
            .filter_map(|c| match c {
                UserInput::LocalImage { path, .. } => Some(path.clone()),
                _ => None,
            })
            .collect()
    }

    pub fn skills(&self) -> Vec<UserMessageSkill> {
        self.content
            .iter()
            .filter_map(|c| match c {
                UserInput::Skill { name, path } => Some(UserMessageSkill {
                    name: name.clone(),
                    path: path.clone(),
                }),
                _ => None,
            })
            .collect()
    }
}

impl AgentMessageItem {
    pub fn new(content: &[AgentMessageContent]) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            content: content.to_vec(),
            phase: None,
            memory_citation: None,
        }
    }

    pub fn as_legacy_events(&self) -> Vec<EventMsg> {
        self.content
            .iter()
            .map(|c| match c {
                AgentMessageContent::Text { text } => EventMsg::AgentMessage(AgentMessageEvent {
                    message: text.clone(),
                    phase: self.phase.clone(),
                    memory_citation: self.memory_citation.clone(),
                }),
            })
            .collect()
    }
}

impl ReasoningItem {
    pub fn as_legacy_events(&self, show_raw_agent_reasoning: bool) -> Vec<EventMsg> {
        let mut events = Vec::new();
        for summary in &self.summary_text {
            events.push(EventMsg::AgentReasoning(AgentReasoningEvent {
                text: summary.clone(),
            }));
        }

        if show_raw_agent_reasoning {
            for entry in &self.raw_content {
                events.push(EventMsg::AgentReasoningRawContent(
                    AgentReasoningRawContentEvent {
                        text: entry.clone(),
                    },
                ));
            }
        }

        events
    }
}

impl WebSearchItem {
    pub fn as_legacy_event(&self) -> EventMsg {
        EventMsg::WebSearchEnd(WebSearchEndEvent {
            call_id: self.id.clone(),
            query: self.query.clone(),
            action: self.action.clone(),
        })
    }
}

impl ImageGenerationItem {
    pub fn as_legacy_event(&self) -> EventMsg {
        EventMsg::ImageGenerationEnd(ImageGenerationEndEvent {
            call_id: self.id.clone(),
            status: self.status.clone(),
            arguments: serde_json::Value::Null,
            revised_prompt: self.revised_prompt.clone(),
            result: self.result.clone(),
            saved_path: self.saved_path.clone(),
            image_url: None,
        })
    }
}

impl FileChangeItem {
    pub fn as_legacy_begin_event(&self, turn_id: String) -> EventMsg {
        EventMsg::PatchApplyBegin(PatchApplyBeginEvent {
            call_id: self.id.clone(),
            turn_id,
            auto_approved: self.auto_approved.unwrap_or(false),
            changes: self.changes.clone(),
        })
    }

    pub fn as_legacy_end_event(&self, turn_id: String) -> Option<EventMsg> {
        let status = self.status.clone()?;
        Some(EventMsg::PatchApplyEnd(PatchApplyEndEvent {
            call_id: self.id.clone(),
            turn_id,
            stdout: self.stdout.clone().unwrap_or_default(),
            stderr: self.stderr.clone().unwrap_or_default(),
            success: status == PatchApplyStatus::Completed,
            changes: self.changes.clone(),
            status,
        }))
    }
}

impl McpToolCallItem {
    /// `started_at_ms` comes from the typed `ItemStartedEvent`; the legacy
    /// alias must carry the same clock so history replay is not time-less.
    pub fn as_legacy_begin_event(&self, started_at_ms: i64) -> EventMsg {
        EventMsg::McpToolCallBegin(McpToolCallBeginEvent {
            call_id: self.id.clone(),
            invocation: McpInvocation {
                server: self.server.clone(),
                tool: self.tool.clone(),
                arguments: (!self.arguments.is_null()).then(|| self.arguments.clone()),
            },
            mcp_app_resource_uri: self.mcp_app_resource_uri.clone(),
            started_at_ms,
        })
    }

    pub fn as_legacy_end_event(&self, completed_at_ms: i64) -> Option<EventMsg> {
        let result: Result<CallToolResult, String> = match (&self.result, &self.error) {
            (Some(result), _) => Ok(result.clone()),
            (None, Some(error)) => Err(error.message.clone()),
            (None, None) => return None,
        };

        Some(EventMsg::McpToolCallEnd(McpToolCallEndEvent {
            call_id: self.id.clone(),
            invocation: McpInvocation {
                server: self.server.clone(),
                tool: self.tool.clone(),
                arguments: (!self.arguments.is_null()).then(|| self.arguments.clone()),
            },
            mcp_app_resource_uri: self.mcp_app_resource_uri.clone(),
            duration: self.duration?,
            completed_at_ms,
            result,
        }))
    }
}

impl TurnItem {
    pub fn id(&self) -> String {
        match self {
            TurnItem::UserMessage(item) => item.id.clone(),
            TurnItem::HookPrompt(item) => item.id.clone(),
            TurnItem::InjectedContext(item) => item.id.clone(),
            TurnItem::AgentMessage(item) => item.id.clone(),
            TurnItem::EventDrivenTool(item) => item.id.clone(),
            TurnItem::EventCommandEvent(item) => item.id.clone(),
            TurnItem::CollabAgentMessage(item) => item.id.clone(),
            TurnItem::Plan(item) => item.id.clone(),
            TurnItem::Reasoning(item) => item.id.clone(),
            TurnItem::WebSearch(item) => item.id.clone(),
            TurnItem::ImageView(item) => item.id.clone(),
            TurnItem::ImageGeneration(item) => item.id.clone(),
            TurnItem::FileChange(item) => item.id.clone(),
            TurnItem::McpToolCall(item) => item.id.clone(),
            TurnItem::McpInput(item) => item.id.clone(),
            TurnItem::ContextCompaction(item) => item.id.clone(),
            TurnItem::Skipped => String::new(),
        }
    }

    pub fn as_legacy_events(&self, show_raw_agent_reasoning: bool) -> Vec<EventMsg> {
        match self {
            TurnItem::UserMessage(item) => vec![item.as_legacy_event()],
            TurnItem::HookPrompt(_) => Vec::new(),
            TurnItem::InjectedContext(_) => Vec::new(),
            TurnItem::AgentMessage(item) => item.as_legacy_events(),
            TurnItem::EventDrivenTool(_) => Vec::new(),
            TurnItem::EventCommandEvent(_) => Vec::new(),
            TurnItem::CollabAgentMessage(_) => Vec::new(),
            TurnItem::Skipped => Vec::new(),
            TurnItem::Plan(_) => Vec::new(),
            TurnItem::WebSearch(item) => vec![item.as_legacy_event()],
            TurnItem::ImageView(item) => {
                vec![EventMsg::ViewImageToolCall(ViewImageToolCallEvent {
                    call_id: item.id.clone(),
                    path: item.path.clone(),
                })]
            }
            TurnItem::ImageGeneration(item) => vec![item.as_legacy_event()],
            TurnItem::FileChange(item) => item
                .as_legacy_end_event(String::new())
                .into_iter()
                .collect(),
            // ItemCompletedEvent overrides this with its own completion clock.
            TurnItem::McpToolCall(item) => item.as_legacy_end_event(0).into_iter().collect(),
            TurnItem::McpInput(_) => Vec::new(),
            TurnItem::Reasoning(item) => item.as_legacy_events(show_raw_agent_reasoning),
            TurnItem::ContextCompaction(item) => vec![item.as_legacy_event()],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_message_preserves_text_part_boundaries() {
        let item = UserMessageItem::new(&[
            UserInput::Text {
                text: "foo".to_string(),
                text_elements: Vec::new(),
            },
            UserInput::Image {
                image_url: "https://example.com/image.png".to_string(),
                attachment_id: None,
            },
            UserInput::Text {
                text: "bar".to_string(),
                text_elements: vec![TextElement::new(ByteRange { start: 0, end: 3 }, None)],
            },
        ]);

        assert_eq!(item.message(), "foo\nbar");
        assert_eq!(
            item.text_elements()
                .into_iter()
                .map(|element| element.byte_range)
                .collect::<Vec<_>>(),
            vec![ByteRange { start: 4, end: 7 }]
        );
    }

    #[test]
    fn event_driven_tool_item_emits_no_legacy_events() {
        let item = TurnItem::EventDrivenTool(super::super::EventDrivenToolItem {
            id: "event-1".to_string(),
            tool: "process_exit_subscribe".to_string(),
            title: "Process exited".to_string(),
            text: "done".to_string(),
        });

        assert!(
            item.as_legacy_events(/*show_raw_agent_reasoning*/ false)
                .is_empty()
        );
    }

    #[test]
    fn collab_agent_message_item_emits_no_legacy_events() {
        let communication = crate::protocol::InterAgentCommunication::new(
            crate::AgentPath::try_from("/root/worker").expect("agent path"),
            crate::AgentPath::root(),
            Vec::new(),
            "done".to_string(),
            crate::protocol::InterAgentOperation::SendMessage,
        );
        let item = TurnItem::CollabAgentMessage(super::super::CollabAgentMessageItem {
            id: "collab-1".to_string(),
            communication,
        });

        assert!(
            item.as_legacy_events(/*show_raw_agent_reasoning*/ false)
                .is_empty()
        );
    }
}
