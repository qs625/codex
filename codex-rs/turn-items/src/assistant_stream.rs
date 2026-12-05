use std::collections::HashMap;

use utils_stream_parser::AssistantTextStreamParser;
use utils_stream_parser::extract_proposed_plan_text;
use utils_stream_parser::strip_citations;
use utils_stream_parser::strip_proposed_plan_blocks;
use protocol::items::AgentMessageContent;
use protocol::items::AgentMessageItem;
use protocol::items::TurnItem;
use protocol::models::ContentItem;
use protocol::models::ResponseItem;
use protocol::protocol::EventMsg;

pub use utils_stream_parser::AssistantTextChunk as ParsedAssistantTextDelta;
pub use utils_stream_parser::ProposedPlanSegment;

#[derive(Debug, Default)]
pub struct AssistantMessageStreamParsers {
    plan_mode: bool,
    parsers_by_item: HashMap<String, AssistantTextStreamParser>,
}

impl AssistantMessageStreamParsers {
    pub fn new(plan_mode: bool) -> Self {
        Self {
            plan_mode,
            parsers_by_item: HashMap::new(),
        }
    }

    fn parser_mut(&mut self, item_id: &str) -> &mut AssistantTextStreamParser {
        let plan_mode = self.plan_mode;
        self.parsers_by_item
            .entry(item_id.to_string())
            .or_insert_with(|| AssistantTextStreamParser::new(plan_mode))
    }

    pub fn seed_item_text(&mut self, item_id: &str, text: &str) -> ParsedAssistantTextDelta {
        if text.is_empty() {
            return ParsedAssistantTextDelta::default();
        }
        self.parser_mut(item_id).push_str(text)
    }

    pub fn parse_delta(&mut self, item_id: &str, delta: &str) -> ParsedAssistantTextDelta {
        self.parser_mut(item_id).push_str(delta)
    }

    pub fn finish_item(&mut self, item_id: &str) -> ParsedAssistantTextDelta {
        let Some(mut parser) = self.parsers_by_item.remove(item_id) else {
            return ParsedAssistantTextDelta::default();
        };
        parser.finish()
    }
}

/// Agent messages are text-only today; concatenate all text entries.
pub fn agent_message_text(item: &AgentMessageItem) -> String {
    item.content
        .iter()
        .map(|entry| match entry {
            AgentMessageContent::Text { text } => text.as_str(),
        })
        .collect()
}


pub fn proposed_plan_text_from_assistant_response_item(item: &ResponseItem) -> Option<String> {
    if let ResponseItem::Message { role, content, .. } = item
        && role == "assistant"
    {
        let mut text = String::new();
        for entry in content {
            if let ContentItem::OutputText { text: chunk } = entry {
                text.push_str(chunk);
            }
        }
        return extract_proposed_plan_text(&text).map(|plan_text| {
            let (plan_text, _citations) = strip_citations(&plan_text);
            plan_text
        });
    }
    None
}

pub fn raw_assistant_output_text_from_item(item: &ResponseItem) -> Option<String> {
    if let ResponseItem::Message { role, content, .. } = item
        && role == "assistant"
    {
        let combined = content
            .iter()
            .filter_map(|content_item| match content_item {
                ContentItem::OutputText { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<String>();
        return Some(combined);
    }
    None
}

pub fn strip_hidden_assistant_markup(text: &str, plan_mode: bool) -> String {
    let (without_citations, _) = strip_citations(text);
    if plan_mode {
        strip_proposed_plan_blocks(&without_citations)
    } else {
        without_citations
    }
}

pub fn last_assistant_message_from_item(item: &ResponseItem, plan_mode: bool) -> Option<String> {
    let combined = raw_assistant_output_text_from_item(item)?;
    if combined.is_empty() {
        return None;
    }
    let stripped = strip_hidden_assistant_markup(&combined, plan_mode);
    if stripped.trim().is_empty() {
        return None;
    }
    Some(stripped)
}

pub fn last_assistant_message_from_turn(responses: &[ResponseItem]) -> Option<String> {
    for item in responses.iter().rev() {
        if let Some(message) = last_assistant_message_from_item(item, /*plan_mode*/ false) {
            return Some(message);
        }
    }
    None
}
