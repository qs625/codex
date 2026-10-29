use super::ApprovalsReviewer;
use super::AskForApproval;
use super::PermissionProfileSelectionParams;
use super::SandboxPolicy;
use super::Turn;
use codex_experimental_api_macros::ExperimentalApi;
use codex_utils_absolute_path::AbsolutePathBuf;
use protocol::config_types::CollaborationMode;
use protocol::config_types::Personality;
use protocol::config_types::ReasoningSummary;
use protocol::openai_models::ReasoningEffort;
use protocol::plan_tool::PlanItemArg as CorePlanItemArg;
use protocol::plan_tool::StepStatus as CorePlanStepStatus;
use protocol::user_input::ByteRange as CoreByteRange;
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
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnSteerResponse {
    pub turn_id: String,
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
    BrowserAnnotation {
        annotation_session_id: String,
        browser_tab_id: String,
        page_url: String,
        page_title: String,
        destination_thread_id: String,
        comment: String,
        selections: Vec<BrowserAnnotationSelection>,
    },
    AppAnnotation {
        request_id: String,
        annotation_id: String,
        surface: String,
        region: String,
        tag: String,
        role: Option<String>,
        label: Option<String>,
        text_excerpt: Option<String>,
        #[serde(default)]
        ancestry_hints: Vec<String>,
        comment: String,
    },
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct BrowserAnnotationSelection {
    pub id: String,
    pub summary: String,
    pub selector_hint: String,
    pub role: Option<String>,
}

impl UserInput {
    pub fn structured_annotation_prompt_text(&self) -> Option<String> {
        let core = self.clone().into_core();
        match core {
            CoreUserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections,
            } => Some(
                protocol::user_input::BrowserAnnotationInput {
                    annotation_session_id,
                    browser_tab_id,
                    page_url,
                    page_title,
                    destination_thread_id,
                    comment,
                    selections,
                }
                .prompt_text(),
            ),
            CoreUserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
            } => Some(
                protocol::user_input::AppAnnotationInput {
                    request_id,
                    annotation_id,
                    surface,
                    region,
                    tag,
                    role,
                    label,
                    text_excerpt,
                    ancestry_hints,
                    comment,
                }
                .prompt_text(),
            ),
            _ => None,
        }
    }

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
            UserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections,
            } => CoreUserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections: selections
                    .into_iter()
                    .map(
                        |selection| protocol::user_input::BrowserAnnotationSelection {
                            id: selection.id,
                            summary: selection.summary,
                            selector_hint: selection.selector_hint,
                            role: selection.role,
                        },
                    )
                    .collect(),
            },
            UserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
            } => CoreUserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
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
            CoreUserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections,
            } => UserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections: selections
                    .into_iter()
                    .map(|selection| BrowserAnnotationSelection {
                        id: selection.id,
                        summary: selection.summary,
                        selector_hint: selection.selector_hint,
                        role: selection.role,
                    })
                    .collect(),
            },
            CoreUserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
            } => UserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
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
            UserInput::BrowserAnnotation {
                annotation_session_id,
                browser_tab_id,
                page_url,
                page_title,
                destination_thread_id,
                comment,
                selections,
            } => protocol::user_input::BrowserAnnotationInput {
                annotation_session_id: annotation_session_id.clone(),
                browser_tab_id: browser_tab_id.clone(),
                page_url: page_url.clone(),
                page_title: page_title.clone(),
                destination_thread_id: destination_thread_id.clone(),
                comment: comment.clone(),
                selections: selections
                    .iter()
                    .cloned()
                    .map(
                        |selection| protocol::user_input::BrowserAnnotationSelection {
                            id: selection.id,
                            summary: selection.summary,
                            selector_hint: selection.selector_hint,
                            role: selection.role,
                        },
                    )
                    .collect(),
            }
            .prompt_text()
            .chars()
            .count(),
            UserInput::AppAnnotation {
                request_id,
                annotation_id,
                surface,
                region,
                tag,
                role,
                label,
                text_excerpt,
                ancestry_hints,
                comment,
            } => protocol::user_input::AppAnnotationInput {
                request_id: request_id.clone(),
                annotation_id: annotation_id.clone(),
                surface: surface.clone(),
                region: region.clone(),
                tag: tag.clone(),
                role: role.clone(),
                label: label.clone(),
                text_excerpt: text_excerpt.clone(),
                ancestry_hints: ancestry_hints.clone(),
                comment: comment.clone(),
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

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnPlanUpdatedNotification {
    pub thread_id: String,
    pub turn_id: String,
    pub explanation: Option<String>,
    pub plan: Vec<TurnPlanStep>,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct TurnPlanStep {
    pub step: String,
    pub status: TurnPlanStepStatus,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum TurnPlanStepStatus {
    Pending,
    InProgress,
    Blocked,
    Completed,
}

impl From<CorePlanItemArg> for TurnPlanStep {
    fn from(value: CorePlanItemArg) -> Self {
        Self {
            step: value.step,
            status: value.status.into(),
        }
    }
}

impl From<CorePlanStepStatus> for TurnPlanStepStatus {
    fn from(value: CorePlanStepStatus) -> Self {
        match value {
            CorePlanStepStatus::Pending => Self::Pending,
            CorePlanStepStatus::InProgress => Self::InProgress,
            CorePlanStepStatus::Blocked => Self::Blocked,
            CorePlanStepStatus::Completed => Self::Completed,
        }
    }
}
