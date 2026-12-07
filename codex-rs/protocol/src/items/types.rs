use crate::event_command::EventCommandEvent;
use crate::mcp::CallToolResult;
use crate::memory_citation::MemoryCitation;
use crate::models::MessagePhase;
use crate::models::ResponseItem;
use crate::models::WebSearchAction;
use crate::protocol::FileChange;
use crate::protocol::InterAgentCommunication;
use crate::protocol::PatchApplyStatus;
use crate::user_input::UserInput;
use utils_absolute_path::AbsolutePathBuf;
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use ts_rs::TS;

#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
#[serde(tag = "type")]
#[ts(tag = "type")]
pub enum TurnItem {
    UserMessage(UserMessageItem),
    HookPrompt(HookPromptItem),
    InjectedContext(InjectedContextItem),
    AgentMessage(AgentMessageItem),
    EventDrivenTool(EventDrivenToolItem),
    EventCommandEvent(EventCommandEventItem),
    CollabAgentMessage(CollabAgentMessageItem),
    Plan(PlanItem),
    Reasoning(ReasoningItem),
    WebSearch(WebSearchItem),
    ImageView(ImageViewItem),
    ImageGeneration(ImageGenerationItem),
    FileChange(FileChangeItem),
    McpToolCall(McpToolCallItem),
    /// An input an MCP server pushed into the agent context out of band.
    ///
    /// This is a display projection of the durable `ResponseItem::McpInput`
    /// fact; it is not a user message and never re-enters the model body.
    McpInput(McpInputItem),
    ContextCompaction(ContextCompactionItem),
    /// Catch-all for item types this build does not model, including the
    /// retired `ConversationArtifact`. Old rollouts that contain them must keep
    /// deserializing; every consumer treats `Skipped` as inert.
    ///
    /// `#[serde(other)]` only matches when the tag is a string that no variant
    /// claims, so a malformed line (missing/non-string tag, bad inner payload of
    /// a known variant) still fails to parse and is still counted.
    #[serde(other)]
    Skipped,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
pub struct UserMessageItem {
    pub id: String,
    pub content: Vec<UserInput>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub model_input_provenance: Option<ModelInputProvenance>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ModelInputProvenance {
    pub segments: Vec<ModelInputProvenanceSegment>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ModelInputProvenanceSegment {
    pub source_input_index: usize,
    pub content: Vec<crate::models::ContentItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
pub struct HookPromptItem {
    pub id: String,
    pub fragments: Vec<HookPromptFragment>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct HookPromptFragment {
    pub text: String,
    pub hook_run_id: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct InjectedContextItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub kind: Option<InjectedContextKind>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub injection_reason: Option<String>,
    pub title: String,
    pub preview: String,
    pub sections: Vec<InjectedContextSection>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum InjectedContextKind {
    Initialization,
    CompactionBoundary,
    InitializationTools,
    CompactionTools,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct InjectedContextSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub id: Option<String>,
    #[serde(default = "default_injected_context_section_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub placement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub order: Option<u32>,
    pub label: String,
    pub text: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "crate::protocol::deserialize_known_init_context_structured"
    )]
    #[ts(optional)]
    pub structured: Option<crate::protocol::InitContextStructured>,
}

fn default_injected_context_section_kind() -> String {
    "other".to_string()
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
#[serde(tag = "type")]
#[ts(tag = "type")]
pub enum AgentMessageContent {
    Text { text: String },
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
/// Assistant-authored message payload used in turn-item streams.
///
/// `phase` is optional because not all providers/models emit it. Consumers
/// should use it when present, but retain legacy completion semantics when it
/// is `None`.
pub struct AgentMessageItem {
    pub id: String,
    pub content: Vec<AgentMessageContent>,
    /// Optional phase metadata carried through from `ResponseItem::Message`.
    ///
    /// This is currently used by TUI rendering to distinguish mid-turn
    /// commentary from a final answer and avoid status-indicator jitter.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub phase: Option<MessagePhase>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub memory_citation: Option<MemoryCitation>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EventDrivenToolItem {
    pub id: String,
    pub tool: String,
    pub title: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct EventCommandEventItem {
    pub id: String,
    pub event: EventCommandEvent,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct CollabAgentMessageItem {
    pub id: String,
    pub communication: InterAgentCommunication,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
pub struct PlanItem {
    pub id: String,
    pub text: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
pub struct ReasoningItem {
    pub id: String,
    pub summary_text: Vec<String>,
    #[serde(default)]
    pub raw_content: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct WebSearchItem {
    pub id: String,
    pub query: String,
    pub action: WebSearchAction,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct ImageViewItem {
    pub id: String,
    pub path: AbsolutePathBuf,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct ImageGenerationItem {
    pub id: String,
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub revised_prompt: Option<String>,
    pub result: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub saved_path: Option<AbsolutePathBuf>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
pub struct FileChangeItem {
    pub id: String,
    pub changes: HashMap<PathBuf, FileChange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub status: Option<PatchApplyStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub auto_approved: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stdout: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stderr: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct McpToolCallItem {
    pub id: String,
    pub server: String,
    pub tool: String,
    pub arguments: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub mcp_app_resource_uri: Option<String>,
    pub status: McpToolCallStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub result: Option<CallToolResult>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<McpToolCallError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "string", optional)]
    pub duration: Option<Duration>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub enum McpToolCallStatus {
    InProgress,
    Completed,
    Failed,
}

/// Display projection of a durable `ResponseItem::McpInput`.
///
/// Carries the same structured facts as the input envelope so the conversation
/// can render provenance (`source`) and the platform-native id (`input_id`)
/// without re-deriving anything. It is never fed back into the model body.
#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct McpInputItem {
    pub id: String,
    pub server_name: String,
    pub input_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source: Option<crate::mcp_input::McpInputSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub attachments: Vec<crate::mcp_input::McpAttachment>,
    #[serde(default)]
    #[ts(type = "unknown")]
    pub content: serde_json::Value,
    /// Wall-clock time the input was pushed, in Unix milliseconds. `None` for
    /// old rollouts; display falls back to the turn clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "number")]
    pub created_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct McpToolCallError {
    pub message: String,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
pub struct ContextCompactionItem {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(rename = "replacementHistory", alias = "replacement_history")]
    #[serde(
        default,
        deserialize_with = "deserialize_context_compaction_replacement_history",
        serialize_with = "serialize_context_compaction_replacement_history"
    )]
    #[ts(rename = "replacementHistory")]
    pub replacement_history: Vec<ContextCompactionReplacementItem>,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS, JsonSchema)]
#[serde(tag = "type", rename_all = "camelCase")]
#[ts(tag = "type", rename_all = "camelCase")]
pub enum ContextCompactionReplacementItem {
    InjectedContext(InjectedContextItem),
    UserMessage(UserMessageItem),
    AgentMessage(AgentMessageItem),
    /// Retired `ConversationArtifact` rows (and any other unmodeled type) are
    /// dropped on read so old compactions still load. They are also filtered
    /// out by `serialize_context_compaction_replacement_history`, so this
    /// serializer never emits a `skipped` entry.
    #[serde(other)]
    Skipped,
}

/// Serialize the replacement history without the catch-all variant. A
/// `ContextCompaction` replayed from an old rollout can hold `Skipped` entries
/// (retired/unmodeled types); writing them back would emit a `skipped` tag no
/// reader models.
fn serialize_context_compaction_replacement_history<S>(
    items: &[ContextCompactionReplacementItem],
    serializer: S,
) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    use serde::ser::SerializeSeq;

    let kept: Vec<_> = items
        .iter()
        .filter(|item| !matches!(item, ContextCompactionReplacementItem::Skipped))
        .collect();
    let mut seq = serializer.serialize_seq(Some(kept.len()))?;
    for item in kept {
        seq.serialize_element(item)?;
    }
    seq.end()
}

fn deserialize_context_compaction_replacement_history<'de, D>(
    deserializer: D,
) -> Result<Vec<ContextCompactionReplacementItem>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    if value.is_null() {
        return Ok(Vec::new());
    }
    serde_json::from_value::<Vec<ContextCompactionReplacementItem>>(value.clone())
        .or_else(|_| {
            serde_json::from_value::<Vec<ResponseItem>>(value)
                .map(context_compaction_replacement_items_from_response_items)
        })
        .map_err(serde::de::Error::custom)
}

pub fn context_compaction_replacement_items_from_response_items(
    items: Vec<ResponseItem>,
) -> Vec<ContextCompactionReplacementItem> {
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            context_compaction_replacement_item_from_response_item(index, item)
        })
        .collect()
}

fn context_compaction_replacement_item_from_response_item(
    index: usize,
    item: ResponseItem,
) -> Option<ContextCompactionReplacementItem> {
    let id = format!("replacement-{index}");
    match item {
        ResponseItem::Message { role, content, .. } if role == "user" => Some(
            ContextCompactionReplacementItem::UserMessage(UserMessageItem {
                id,
                content: content
                    .iter()
                    .enumerate()
                    .filter_map(|(content_index, item)| match item {
                        crate::models::ContentItem::InputText { text } => {
                            let is_adjacent_image_marker =
                                (crate::models::is_image_open_tag_text(text)
                                    || crate::models::is_local_image_open_tag_text(text))
                                    && matches!(
                                        content.get(content_index + 1),
                                        Some(crate::models::ContentItem::InputImage { .. })
                                    )
                                    || content_index > 0
                                        && (crate::models::is_image_close_tag_text(text)
                                            || crate::models::is_local_image_close_tag_text(text))
                                        && matches!(
                                            content.get(content_index - 1),
                                            Some(crate::models::ContentItem::InputImage { .. })
                                        );
                            if is_adjacent_image_marker {
                                return None;
                            }
                            Some(crate::user_input::UserInput::Text {
                                text: text.clone(),
                                text_elements: Vec::new(),
                            })
                        }
                        crate::models::ContentItem::InputImage { image_url, .. } => {
                            let attachment_id = content_index
                                .checked_sub(1)
                                .and_then(|previous| content.get(previous))
                                .and_then(|item| match item {
                                    crate::models::ContentItem::InputText { text } => {
                                        crate::models::image_attachment_id_from_open_tag_text(text)
                                    }
                                    _ => None,
                                })
                                .map(str::to_owned);
                            Some(crate::user_input::UserInput::Image {
                                image_url: image_url.clone(),
                                attachment_id,
                            })
                        }
                        _ => None,
                    })
                    .collect(),
                model_input_provenance: None,
            }),
        ),
        ResponseItem::Message {
            role,
            content,
            phase,
            ..
        } if role == "assistant" => Some(ContextCompactionReplacementItem::AgentMessage(
            AgentMessageItem {
                id,
                content: content
                    .into_iter()
                    .filter_map(|item| match item {
                        crate::models::ContentItem::OutputText { text } => {
                            Some(AgentMessageContent::Text { text })
                        }
                        _ => None,
                    })
                    .collect(),
                phase,
                memory_citation: None,
            },
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::ContentItem;
    use serde_json::json;

    #[test]
    fn compact_replacement_preserves_adjacent_image_attachment_id() {
        let attachment_id = "img-0123456789abcdef0123456789abcdef";
        let items =
            context_compaction_replacement_items_from_response_items(vec![ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![
                    ContentItem::InputText {
                        text: crate::models::image_open_tag_text_with_attachment_id(attachment_id),
                    },
                    ContentItem::InputImage {
                        image_url: "data:image/png;base64,abc".to_string(),
                        detail: Some(crate::models::DEFAULT_IMAGE_DETAIL),
                    },
                    ContentItem::InputText {
                        text: crate::models::image_close_tag_text(),
                    },
                ],
                phase: None,
            }]);

        let [ContextCompactionReplacementItem::UserMessage(user)] = items.as_slice() else {
            panic!("expected one replacement user message");
        };
        assert_eq!(
            user.content,
            vec![crate::user_input::UserInput::Image {
                image_url: "data:image/png;base64,abc".to_string(),
                attachment_id: Some(attachment_id.to_string()),
            }]
        );
    }

    /// The retired `ConversationArtifact` item type must not break old
    /// rollouts: it deserializes to the inert `Skipped` variant instead of
    /// failing the line.
    #[test]
    fn retired_conversation_artifact_item_deserializes_as_skipped() {
        let item: TurnItem = serde_json::from_value(json!({
            "type": "ConversationArtifact",
            "id": "artifact-1",
            "title": "Inline page",
            "mimeType": "text/html",
            "content": "<main>Hello</main>",
            "language": "html",
            "truncated": false
        }))
        .expect("retired artifact item must still deserialize");

        assert!(matches!(item, TurnItem::Skipped));
    }

    #[test]
    fn unknown_turn_item_type_deserializes_as_skipped() {
        let item: TurnItem = serde_json::from_value(json!({
            "type": "SomeFutureItem",
            "anything": [1, 2, 3]
        }))
        .expect("unknown item type must deserialize as skipped");

        assert!(matches!(item, TurnItem::Skipped));
    }

    /// The catch-all must not swallow genuinely malformed input: a missing or
    /// non-string tag, or a bad payload for a known variant, still fails.
    #[test]
    fn malformed_turn_items_still_fail_to_deserialize() {
        for malformed in [
            json!({"id": "u1"}),
            json!({"type": 7, "id": "u1"}),
            json!({"type": "UserMessage"}),
            json!(null),
        ] {
            assert!(
                serde_json::from_value::<TurnItem>(malformed.clone()).is_err(),
                "malformed turn item must not deserialize: {malformed}"
            );
        }
    }

    #[test]
    fn retired_artifact_in_compaction_replacement_history_is_skipped() {
        let item: ContextCompactionReplacementItem = serde_json::from_value(json!({
            "type": "conversationArtifact",
            "id": "artifact-1",
            "content": "x"
        }))
        .expect("retired artifact replacement must still deserialize");

        assert!(matches!(item, ContextCompactionReplacementItem::Skipped));
    }

    /// A compaction replayed from an old rollout can carry `Skipped`
    /// replacements; serializing it must drop them rather than emit a
    /// `skipped` tag that no reader models.
    #[test]
    fn skipped_replacements_are_not_serialized() {
        let compaction = ContextCompactionItem {
            id: "compaction-1".into(),
            summary: None,
            replacement_history: vec![
                ContextCompactionReplacementItem::UserMessage(UserMessageItem {
                    id: "u1".into(),
                    content: Vec::new(),
                    model_input_provenance: None,
                }),
                ContextCompactionReplacementItem::Skipped,
            ],
        };

        let value = serde_json::to_value(&compaction).expect("serialize compaction");
        let replacements = value
            .get("replacementHistory")
            .and_then(serde_json::Value::as_array)
            .expect("replacementHistory array");
        assert_eq!(replacements.len(), 1, "Skipped must be dropped: {value}");
        assert_eq!(
            replacements[0].get("type").and_then(|v| v.as_str()),
            Some("userMessage")
        );
        assert!(
            !value.to_string().contains("skipped"),
            "no skipped tag may be serialized: {value}"
        );
    }

    #[test]
    fn injected_context_kind_is_optional_and_uses_camel_case_wire_value() {
        let legacy: InjectedContextItem = serde_json::from_value(json!({
            "id": "ctx-legacy",
            "title": "Init Context",
            "preview": "Environment",
            "sections": []
        }))
        .expect("legacy injected context should deserialize");
        assert_eq!(legacy.kind, None);
        assert_eq!(
            serde_json::to_value(legacy).expect("legacy context should serialize"),
            json!({
                "id": "ctx-legacy",
                "title": "Init Context",
                "preview": "Environment",
                "sections": []
            })
        );

        let tools = InjectedContextItem {
            id: "tools-1".into(),
            kind: Some(InjectedContextKind::InitializationTools),
            injection_reason: Some("initialization".into()),
            title: "Initialization Tools".into(),
            preview: "1 tool specification captured at initialization".into(),
            sections: vec![InjectedContextSection {
                id: Some("tools-1:0".into()),
                kind: "tools".into(),
                channel: Some("developer".into()),
                placement: Some("initialContext".into()),
                order: Some(0),
                label: "Tools".into(),
                text: "[]".into(),
                structured: Some(crate::protocol::InitContextStructured::Tools {
                    tools: Vec::new(),
                }),
            }],
        };
        let serialized =
            serde_json::to_value(&tools).expect("initialization tools context should serialize");
        assert_eq!(serialized.get("kind"), Some(&json!("initializationTools")));
        assert_eq!(
            serialized.get("injectionReason"),
            Some(&json!("initialization"))
        );
        assert_eq!(
            serialized.pointer("/sections/0/structured/type"),
            Some(&json!("tools"))
        );
        let completed =
            crate::protocol::EventMsg::ItemCompleted(crate::protocol::ItemCompletedEvent {
                thread_id: crate::ThreadId::new(),
                turn_id: "turn-1".into(),
                item: TurnItem::InjectedContext(tools),
                completed_at_ms: 1,
            });
        let completed_json = serde_json::to_value(completed).expect("serialize live ItemCompleted");
        assert_eq!(
            completed_json.pointer("/item/injectionReason"),
            Some(&json!("initialization"))
        );
        assert_eq!(
            completed_json.pointer("/item/sections/0/structured/type"),
            Some(&json!("tools"))
        );
    }
}
