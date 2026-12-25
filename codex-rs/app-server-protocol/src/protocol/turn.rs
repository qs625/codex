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
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::PathBuf;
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
pub struct ThreadInputParams {
    pub thread_id: String,
    pub input: Vec<UserInput>,
    /// When `true`, append the input to the thread's next-turn queue instead of
    /// injecting it into the running turn. If the running turn is still working
    /// (for example it recovered from a retry or is executing a tool call) the
    /// queued input is admitted into that turn at its next sampling boundary;
    /// otherwise it stays parked until the next turn starts. When the thread is
    /// idle the queued input starts a new turn immediately. Defaults to
    /// `false`, which is the plain "send this now" semantics.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub queue_for_next_turn: bool,
    /// Optional active turn id precondition for the queued (`queueForNextTurn`)
    /// path. When set, the request fails with an `ExpectedTurnMismatch` error if
    /// it does not match the currently active turn. Empty means "no
    /// precondition" and is the default.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub expected_turn_id: String,
    /// Optional turn-scoped Responses API client metadata.
    #[experimental("thread/input.responsesapiClientMetadata")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub responsesapi_client_metadata: Option<HashMap<String, String>>,
    /// Optional turn-scoped environments.
    ///
    /// Omitted uses the thread sticky environments. Empty disables
    /// environment access for this turn. Non-empty selects the first
    /// environment as the current turn environment for this turn.
    #[experimental("thread/input.environments")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub environments: Option<Vec<TurnEnvironmentParams>>,
    /// Override the working directory for this turn and subsequent turns.
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub cwd: Option<PathBuf>,
    /// Replace the thread's runtime workspace roots for this turn and
    /// subsequent turns. Relative paths are resolved against the effective
    /// cwd for the turn.
    #[experimental("thread/input.runtimeWorkspaceRoots")]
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
    #[experimental("thread/input.permissions")]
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
    #[experimental("thread/input.collaborationMode")]
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub collaboration_mode: Option<CollaborationMode>,
}

/// The turn accepted for the input.
///
/// `thread/input` is the single "send this input" entry point. By default it
/// injects the input into the running turn (the same path a steer used) and
/// starts a new turn when the thread is idle. With `queueForNextTurn` the input
/// goes onto the idle next-turn queue instead, matching the composer's "send in
/// order" affordance; a running turn that is still working admits it at its
/// next sampling boundary, while a turn that has already produced its final
/// answer leaves it parked. When the thread is idle the queued input starts a
/// new turn immediately.
///
/// The response carries the affected turn so callers can apply it directly; the
/// rest of the turn lifecycle still arrives through thread/turn notifications.
/// `turn` is `null` only for input that starts no turn — i.e. inter-agent
/// envelopes, which are delivered as `ResponseItem::InterAgentCommunication`
/// without starting a model turn.
#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct ThreadInputResponse {
    #[cfg_attr(feature = "schema-export", ts(optional = nullable))]
    pub turn: Option<Turn>,
}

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

/// Project a core `UserInput` onto the app-server wire representation.
///
/// `CoreUserInput` is `#[non_exhaustive]`, so a new core variant would compile
/// through this match. Returning `None` (instead of panicking) keeps an
/// unmodeled variant from crashing live notifications and history replay; the
/// caller drops it and logs at the protocol edge.
pub fn user_input_from_core(value: CoreUserInput) -> Option<UserInput> {
    Some(match value {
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
        _ => return None,
    })
}

/// Infallible projection for callers that need a value.
///
/// Unknown core variants (possible because `CoreUserInput` is
/// `#[non_exhaustive]`) become a conservative placeholder instead of panicking.
impl From<CoreUserInput> for UserInput {
    fn from(value: CoreUserInput) -> Self {
        user_input_from_core(value).unwrap_or_else(|| {
            tracing::warn!("projecting unsupported core user input variant as placeholder");
            UserInput::Text {
                text: "[unsupported user input variant]".to_string(),
                text_elements: Vec::new(),
            }
        })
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
