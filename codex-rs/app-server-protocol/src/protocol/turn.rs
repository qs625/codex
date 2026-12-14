use super::ApprovalsReviewer;
use super::AskForApproval;
use super::PermissionProfileSelectionParams;
use super::SandboxPolicy;
use super::Turn;
use experimental_api_macros::ExperimentalApi;
use utils_absolute_path::AbsolutePathBuf;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::config_types::ReasoningSummary;
use protocol::openai_models::ReasoningEffort;
use protocol::user_input::ByteRange as CoreByteRange;
use protocol::user_input::ConversationAnnotationSelection;
use protocol::user_input::ConversationAnnotationSource;
use protocol::user_input::TextElement as CoreTextElement;
use protocol::user_input::UserInput as CoreUserInput;
#[cfg(feature = "schema-export")]
#[cfg(feature = "schema-export")]
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(feature = "schema-export")]
#[cfg(feature = "schema-export")]
use ts_rs::TS;

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum TurnStatus {
    Completed,
    Interrupted,
    Failed,
    InProgress,
}

// Turn APIs
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, ExperimentalApi)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnEnvironmentParams {
    pub environment_id: String,
    pub cwd: AbsolutePathBuf,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq, ExperimentalApi)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnStartParams {
    pub thread_id: String,
    pub input: Vec<UserInput>,
    /// Optional turn-scoped Responses API client metadata.
    #[experimental("turn/start.responsesapiClientMetadata")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub responsesapi_client_metadata: Option<HashMap<String, String>>,
    /// Optional turn-scoped environments.
    ///
    /// Omitted uses the thread sticky environments. Empty disables
    /// environment access for this turn. Non-empty selects the first
    /// environment as the current turn environment for this turn.
    #[experimental("turn/start.environments")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub environments: Option<Vec<TurnEnvironmentParams>>,
    /// Override the working directory for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub cwd: Option<PathBuf>,
    /// Replace the thread's runtime workspace roots for this turn and
    /// subsequent turns. Relative paths are resolved against the effective
    /// cwd for the turn.
    #[experimental("turn/start.runtimeWorkspaceRoots")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub runtime_workspace_roots: Option<Vec<PathBuf>>,
    /// Override the approval policy for this turn and subsequent turns.
    #[experimental(nested)]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub approval_policy: Option<AskForApproval>,
    /// Override where approval requests are routed for review on this turn and
    /// subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub approvals_reviewer: Option<ApprovalsReviewer>,
    /// Override the sandbox policy for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub sandbox_policy: Option<SandboxPolicy>,
    /// Select a named permissions profile id for this turn and subsequent
    /// turns. Cannot be combined with `sandboxPolicy`.
    #[experimental("turn/start.permissions")]
    #[cfg_attr(feature = "schema-export", schemars(with = "Option<String>"))]
    #[cfg_attr(feature = "schema-export", ts(type = "string | null"))]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub permissions: Option<PermissionProfileSelectionParams>,
    /// Override the model for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub model: Option<String>,
    /// Override the model provider for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub model_provider: Option<String>,
    /// Override the service tier for this turn and subsequent turns.
    #[serde(
        default,
        deserialize_with = "crate::protocol::serde_helpers::deserialize_double_option",
        serialize_with = "crate::protocol::serde_helpers::serialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub service_tier: Option<Option<String>>,
    /// Override the reasoning effort for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub effort: Option<ReasoningEffort>,
    /// Override the reasoning summary for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub summary: Option<ReasoningSummary>,
    /// Override the personality for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub personality: Option<Personality>,
    /// Optional JSON Schema used to constrain the final assistant message for
    /// this turn.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub output_schema: Option<JsonValue>,

    /// EXPERIMENTAL - Set a pre-set collaboration mode.
    /// Takes precedence over model, reasoning_effort, and developer instructions if set.
    ///
    /// For `collaboration_mode.settings.developer_instructions`, `null` means
    /// "use the built-in instructions for the selected mode".
    #[experimental("turn/start.collaborationMode")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub collaboration_mode: Option<CollaborationMode>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnStartResponse {
    pub turn: Turn,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq, ExperimentalApi)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnSteerParams {
    pub thread_id: String,
    pub input: Vec<UserInput>,
    /// Optional turn-scoped Responses API client metadata.
    #[experimental("turn/steer.responsesapiClientMetadata")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub responsesapi_client_metadata: Option<HashMap<String, String>>,
    /// Required active turn id precondition. The request fails when it does not
    /// match the currently active turn.
    pub expected_turn_id: String,
    /// When `true`, append the input to the thread's next-turn queue instead of
    /// steering the active turn. The input stays unconsumed until the next
    /// turn starts (and starts one immediately when the thread is idle).
    /// Defaults to `false`, preserving the existing steer behavior.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queue_for_next_turn: bool,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnSteerResponse {
    pub turn_id: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Default, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadInputParams {
    pub thread_id: String,
    pub input: Vec<UserInput>,
    /// When `true`, append the input to the thread's next-turn queue instead of
    /// injecting it into the running turn. The queued input stays unconsumed
    /// until the next turn starts, and starts one immediately when the thread is
    /// idle. Defaults to `false`, which is the plain "send this now" semantics.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queue_for_next_turn: bool,
}

/// Acknowledgement that the input was accepted for the thread.
///
/// `thread/input` is the single "send this input" entry point. By default it
/// injects the input into the running turn (the same path a steer uses) and
/// starts a new turn when the thread is idle. With `queueForNextTurn` the input
/// is parked on the idle next-turn queue instead, matching the composer's
/// "send in order" affordance.
///
/// The response intentionally carries no turn identity: callers observe
/// progress through thread/turn notifications, not through this response.
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadInputResponse {}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnInterruptParams {
    pub thread_id: String,
    pub turn_id: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnInterruptResponse {}

// User input types
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ByteRange {
    pub start: usize,
    pub end: usize,
}

impl From<CoreByteRange> for ByteRange {
    fn from(value: CoreByteRange) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

impl From<ByteRange> for CoreByteRange {
    fn from(value: ByteRange) -> Self {
        Self {
            start: value.start,
            end: value.end,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TextElement {
    /// Byte range in the parent `text` buffer that this element occupies.
    pub byte_range: ByteRange,
    /// Optional human-readable placeholder for the element, displayed in the UI.
    placeholder: Option<String>,
}

impl TextElement {
    pub fn new(byte_range: ByteRange, placeholder: Option<String>) -> Self {
        Self {
            byte_range,
            placeholder,
        }
    }

    pub fn set_placeholder(&mut self, placeholder: Option<String>) {
        self.placeholder = placeholder;
    }

    pub fn placeholder(&self) -> Option<&str> {
        self.placeholder.as_deref()
    }
}

impl From<CoreTextElement> for TextElement {
    fn from(value: CoreTextElement) -> Self {
        Self::new(
            value.byte_range.into(),
            value._placeholder_for_conversion_only().map(str::to_string),
        )
    }
}

impl From<TextElement> for CoreTextElement {
    fn from(value: TextElement) -> Self {
        Self::new(value.byte_range.into(), value.placeholder)
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(tag = "type"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum UserInput {
    Text {
        text: String,
        /// UI-defined spans within `text` used to render or persist special elements.
        #[serde(default)]
        text_elements: Vec<TextElement>,
    },
    Image {
        url: String,
    },
    LocalImage {
        path: PathBuf,
    },
    Skill {
        name: String,
        path: PathBuf,
    },
    Mention {
        name: String,
        path: String,
    },
    ConversationAnnotation {
        id: String,
        #[serde(rename = "destinationThreadId")]
        #[cfg_attr(feature = "schema-export", ts(rename = "destinationThreadId"))]
        destination_thread_id: String,
        source: ConversationAnnotationSource,
        comment: String,
        selections: Vec<ConversationAnnotationSelection>,
    },
    /// Client-authored inter-agent message envelope.
    ///
    /// The client owns agent identity, so `author` / `recipient` are opaque
    /// strings the server records verbatim. The tag is `inter_agent` to match
    /// the shipped client wire form.
    #[serde(rename = "inter_agent")]
    #[cfg_attr(feature = "schema-export", ts(rename = "inter_agent"))]
    InterAgent {
        author: String,
        recipient: String,
        #[serde(default)]
        operation: String,
        #[serde(default)]
        content: String,
    },
}

impl UserInput {
    pub fn into_core(self) -> CoreUserInput {
        match self {
            UserInput::Text {
                text,
                text_elements,
            } => CoreUserInput::Text {
                text,
                text_elements: text_elements.into_iter().map(Into::into).collect(),
            },
            UserInput::Image { url } => CoreUserInput::Image {
                image_url: url,
                attachment_id: None,
            },
            UserInput::LocalImage { path } => CoreUserInput::LocalImage {
                path,
                attachment_id: None,
            },
            UserInput::Skill { name, path } => CoreUserInput::Skill { name, path },
            UserInput::Mention { name, path } => CoreUserInput::Mention { name, path },
            UserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            } => CoreUserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            },
            UserInput::InterAgent {
                author,
                recipient,
                operation,
                content,
            } => CoreUserInput::InterAgent {
                author,
                recipient,
                operation,
                content,
            },
        }
    }
}

impl From<CoreUserInput> for UserInput {
    fn from(value: CoreUserInput) -> Self {
        match value {
            CoreUserInput::Text {
                text,
                text_elements,
            } => UserInput::Text {
                text,
                text_elements: text_elements.into_iter().map(Into::into).collect(),
            },
            CoreUserInput::Image { image_url, .. } => UserInput::Image { url: image_url },
            CoreUserInput::LocalImage { path, .. } => UserInput::LocalImage { path },
            CoreUserInput::Skill { name, path } => UserInput::Skill { name, path },
            CoreUserInput::Mention { name, path } => UserInput::Mention { name, path },
            CoreUserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            } => UserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            },
            CoreUserInput::InterAgent {
                author,
                recipient,
                operation,
                content,
            } => UserInput::InterAgent {
                author,
                recipient,
                operation,
                content,
            },
            _ => unreachable!("unsupported user input variant"),
        }
    }
}

impl UserInput {
    pub fn text_char_count(&self) -> usize {
        match self {
            UserInput::Text { text, .. } => text.chars().count(),
            UserInput::Image { .. }
            | UserInput::LocalImage { .. }
            | UserInput::Skill { .. }
            | UserInput::Mention { .. } => 0,
            UserInput::InterAgent {
                author,
                recipient,
                operation,
                content,
            } => author.chars().count()
                + recipient.chars().count()
                + operation.chars().count()
                + content.chars().count(),
            UserInput::ConversationAnnotation {
                id,
                destination_thread_id,
                source,
                comment,
                selections,
            } => protocol::user_input::ConversationAnnotationInput {
                id: id.clone(),
                destination_thread_id: destination_thread_id.clone(),
                source: source.clone(),
                comment: comment.clone(),
                selections: selections.clone(),
            }
            .prompt_text()
            .chars()
            .count(),
        }
    }
}
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnStartedNotification {
    pub thread_id: String,
    pub turn: Turn,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct Usage {
    pub input_tokens: i32,
    pub cached_input_tokens: i32,
    pub output_tokens: i32,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnCompletedNotification {
    pub thread_id: String,
    pub turn: Turn,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
/// Notification that the turn-level unified diff has changed.
/// Contains the latest aggregated diff across all file changes in the turn.
pub struct TurnDiffUpdatedNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub diff: String,
}
