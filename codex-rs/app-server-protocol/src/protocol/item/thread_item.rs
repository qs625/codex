use super::super::shared::camel_case_enum_from_core;
use crate::protocol::ExecPolicyAmendment;
use crate::protocol::McpToolCallError;
use crate::protocol::McpToolCallResult;
use crate::protocol::ThreadGoal;
use crate::protocol::ThreadGoalStatus;
use crate::protocol::UserInput;
use protocol::event_command::EventCommandEventKind as CoreEventCommandEventKind;
use protocol::items::McpToolCallStatus as CoreMcpToolCallStatus;
use protocol::memory_citation::MemoryCitation as CoreMemoryCitation;
use protocol::memory_citation::MemoryCitationEntry as CoreMemoryCitationEntry;
use protocol::models::MessagePhase;
use protocol::models::ThreadGoalUpdateEventAction as CoreThreadGoalUpdateEventAction;
use protocol::models::ThreadGoalUpdateEventSource as CoreThreadGoalUpdateEventSource;
use protocol::models::WorkflowRunProgressEvent as CoreWorkflowRunProgressEvent;
use protocol::models::WorkflowRunProgressKind as CoreWorkflowRunProgressKind;
use protocol::openai_models::ReasoningEffort;
use protocol::parse_command::ParsedCommand as CoreParsedCommand;
use protocol::protocol::AgentStatus as CoreAgentStatus;
use protocol::protocol::ExecCommandSource as CoreExecCommandSource;
use protocol::protocol::ExecCommandStatus as CoreExecCommandStatus;
use protocol::protocol::InterAgentContentPart as CoreInterAgentContentPart;
use protocol::protocol::InterAgentOperation as CoreInterAgentOperation;
use protocol::protocol::PatchApplyStatus as CorePatchApplyStatus;
use protocol::protocol::ThreadLifecycleFinalStatus;
use protocol::protocol::ThreadLifecycleStatus;
#[cfg(feature = "schema-export")]
use schemars::JsonSchema;
use serde::Deserialize;
use serde::Serialize;
use serde_json::Value as JsonValue;
use std::collections::HashMap;
use std::path::PathBuf;
#[cfg(feature = "schema-export")]
use ts_rs::TS;
use utils_absolute_path::AbsolutePathBuf;

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CommandExecutionApprovalDecision {
    Accept,
    AcceptForSession,
    AcceptWithExecpolicyAmendment {
        execpolicy_amendment: ExecPolicyAmendment,
    },
    ApplyNetworkPolicyAmendment {
        network_policy_amendment: crate::protocol::NetworkPolicyAmendment,
    },
    Decline,
    Cancel,
}

impl From<protocol::protocol::ReviewDecision> for CommandExecutionApprovalDecision {
    fn from(value: protocol::protocol::ReviewDecision) -> Self {
        match value {
            protocol::protocol::ReviewDecision::Approved => Self::Accept,
            protocol::protocol::ReviewDecision::ApprovedExecpolicyAmendment {
                proposed_execpolicy_amendment,
            } => Self::AcceptWithExecpolicyAmendment {
                execpolicy_amendment: proposed_execpolicy_amendment.into(),
            },
            protocol::protocol::ReviewDecision::ApprovedForSession => Self::AcceptForSession,
            protocol::protocol::ReviewDecision::NetworkPolicyAmendment {
                network_policy_amendment,
            } => Self::ApplyNetworkPolicyAmendment {
                network_policy_amendment: network_policy_amendment.into(),
            },
            protocol::protocol::ReviewDecision::Abort => Self::Cancel,
            protocol::protocol::ReviewDecision::Denied
            | protocol::protocol::ReviewDecision::TimedOut => Self::Decline,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum FileChangeApprovalDecision {
    Accept,
    AcceptForSession,
    Decline,
    Cancel,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "snake_case")]
#[cfg_attr(feature = "schema-export", ts(tag = "type", rename_all = "snake_case"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum InterAgentDisplayContentPart {
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    Text { text: String },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ImageRef {
        attachment_id: String,
        image_url: Option<String>,
    },
}

impl From<CoreInterAgentContentPart> for InterAgentDisplayContentPart {
    fn from(value: CoreInterAgentContentPart) -> Self {
        match value {
            CoreInterAgentContentPart::Text { text } => Self::Text { text },
            CoreInterAgentContentPart::ImageRef {
                attachment_id,
                image_url,
            } => Self::ImageRef {
                attachment_id,
                image_url,
            },
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(tag = "type"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CommandAction {
    Read {
        command: String,
        name: String,
        path: AbsolutePathBuf,
    },
    ListFiles {
        command: String,
        path: Option<String>,
    },
    Search {
        command: String,
        query: Option<String>,
        path: Option<String>,
    },
    Unknown {
        command: String,
    },
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct MemoryCitation {
    pub entries: Vec<MemoryCitationEntry>,
    pub thread_ids: Vec<String>,
}

impl From<CoreMemoryCitation> for MemoryCitation {
    fn from(value: CoreMemoryCitation) -> Self {
        Self {
            entries: value.entries.into_iter().map(Into::into).collect(),
            thread_ids: value.rollout_ids,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct MemoryCitationEntry {
    pub path: String,
    pub line_start: u32,
    pub line_end: u32,
    pub note: String,
}

impl From<CoreMemoryCitationEntry> for MemoryCitationEntry {
    fn from(value: CoreMemoryCitationEntry) -> Self {
        Self {
            path: value.path,
            line_start: value.line_start,
            line_end: value.line_end,
            note: value.note,
        }
    }
}

impl CommandAction {
    pub fn into_core(self) -> CoreParsedCommand {
        match self {
            CommandAction::Read {
                command: cmd,
                name,
                path,
            } => CoreParsedCommand::Read {
                cmd,
                name,
                path: path.into_path_buf(),
            },
            CommandAction::ListFiles { command: cmd, path } => {
                CoreParsedCommand::ListFiles { cmd, path }
            }
            CommandAction::Search {
                command: cmd,
                query,
                path,
            } => CoreParsedCommand::Search { cmd, query, path },
            CommandAction::Unknown { command: cmd } => CoreParsedCommand::Unknown { cmd },
        }
    }

    pub fn from_core_with_cwd(value: CoreParsedCommand, cwd: &AbsolutePathBuf) -> Self {
        match value {
            CoreParsedCommand::Read { cmd, name, path } => CommandAction::Read {
                command: cmd,
                name,
                path: cwd.join(path),
            },
            CoreParsedCommand::ListFiles { cmd, path } => {
                CommandAction::ListFiles { command: cmd, path }
            }
            CoreParsedCommand::Search { cmd, query, path } => CommandAction::Search {
                command: cmd,
                query,
                path,
            },
            CoreParsedCommand::Unknown { cmd } => CommandAction::Unknown { command: cmd },
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(tag = "type"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum ThreadItem {
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    UserMessage {
        id: String,
        content: Vec<UserInput>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        model_input_provenance: Option<protocol::items::ModelInputProvenance>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    HookPrompt {
        id: String,
        fragments: Vec<HookPromptFragment>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    InjectedContext {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        kind: Option<protocol::items::InjectedContextKind>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        injection_reason: Option<String>,
        title: String,
        preview: String,
        sections: Vec<InjectedContextSection>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    AgentMessage {
        id: String,
        text: String,
        #[serde(default)]
        phase: Option<MessagePhase>,
        #[serde(default)]
        memory_citation: Option<MemoryCitation>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    Plan { id: String, text: String },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    Reasoning {
        id: String,
        #[serde(default)]
        summary: Vec<String>,
        #[serde(default)]
        content: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CommandExecution {
        id: String,
        command: String,
        cwd: AbsolutePathBuf,
        process_id: Option<String>,
        #[serde(default)]
        source: CommandExecutionSource,
        status: CommandExecutionStatus,
        notify_on: Option<CommandExecutionNotifyOn>,
        command_actions: Vec<CommandAction>,
        aggregated_output: Option<String>,
        exit_code: Option<i32>,
        #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CodeModeCellNotification {
        id: String,
        origin_turn_id: String,
        origin_call_id: String,
        cell_id: String,
        status: protocol::models::CodeModeCellStatus,
        content: Vec<protocol::models::ContentItem>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CommandExecutionNotification {
        id: String,
        command_item_id: String,
        kind: CommandExecutionNotificationKind,
        message: String,
        output: Option<String>,
        exit_code: Option<i32>,
        #[cfg_attr(feature = "schema-export", ts(type = "number"))]
        created_at_ms: i64,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CommandWait {
        id: String,
        command_id: String,
        status: CommandWaitStatus,
        notification: Option<CommandWaitNotificationKind>,
        exit_code: Option<i32>,
        wall_time_seconds: f64,
        #[cfg_attr(feature = "schema-export", ts(type = "number"))]
        wait_timeout_ms: i64,
        #[cfg_attr(feature = "schema-export", ts(type = "number"))]
        created_at_ms: i64,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CommandWriteStdin {
        id: String,
        command_id: String,
        bytes_written: usize,
        contains_newline: bool,
        #[cfg_attr(feature = "schema-export", ts(type = "number"))]
        created_at_ms: i64,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    FileChange {
        id: String,
        changes: Vec<FileUpdateChange>,
        status: PatchApplyStatus,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    McpToolCall {
        id: String,
        server: String,
        tool: String,
        status: McpToolCallStatus,
        arguments: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        mcp_app_resource_uri: Option<String>,
        result: Option<Box<McpToolCallResult>>,
        error: Option<McpToolCallError>,
        #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    McpInput {
        id: String,
        server_name: String,
        input_id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        source: Option<protocol::mcp_input::McpInputSource>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<protocol::mcp_input::McpAttachment>,
        #[serde(default)]
        #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
        content: JsonValue,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    BuiltinToolCall {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        started_at_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        completed_at_ms: Option<i64>,
        tool: String,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
        arguments: JsonValue,
        status: DynamicToolCallStatus,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown | null"))]
        output: Option<JsonValue>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    DynamicToolCall {
        id: String,
        namespace: Option<String>,
        tool: String,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
        arguments: JsonValue,
        status: DynamicToolCallStatus,
        content_items: Option<Vec<super::DynamicToolCallOutputContentItem>>,
        success: Option<bool>,
        #[cfg_attr(feature = "schema-export", ts(type = "number | null"))]
        duration_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    EventDrivenToolCall {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        started_at_ms: Option<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        completed_at_ms: Option<i64>,
        tool: String,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
        arguments: JsonValue,
        status: DynamicToolCallStatus,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown | null"))]
        output: Option<JsonValue>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    EventDrivenTool {
        id: String,
        tool: String,
        title: String,
        text: String,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    EventCommandCall {
        id: String,
        subscription_id: String,
        command: String,
        cwd: Option<String>,
        label: Option<String>,
        status: DynamicToolCallStatus,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown | null"))]
        output: Option<JsonValue>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    EventCommandEvent {
        id: String,
        subscription_id: String,
        kind: EventCommandEventKind,
        label: Option<String>,
        command: String,
        cwd: Option<String>,
        line: Option<String>,
        sequence: Option<u32>,
        exit_code: Option<i32>,
        signal: Option<String>,
        message: Option<String>,
        truncated: bool,
        #[cfg_attr(feature = "schema-export", ts(type = "number"))]
        created_at: i64,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    WorkflowRunProgress {
        id: String,
        event: ThreadWorkflowRunProgressEvent,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ThreadGoalUpdate {
        id: String,
        goal: ThreadGoal,
        action: ThreadGoalUpdateAction,
        source: ThreadGoalUpdateSource,
        previous_status: Option<ThreadGoalStatus>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ClientRecovery {
        id: String,
        activation_id: String,
        release_id: String,
        reason: String,
        occurred_at: String,
        fallback_release_id: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ModelStreamRecovery {
        id: String,
        committed_item_count: usize,
        reason: protocol::protocol::ModelStreamRecoveryReason,
        occurred_at_ms: i64,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CollabAgentMessage {
        id: String,
        operation: CollabAgentOperation,
        sender_thread_id: Option<String>,
        sender_path: String,
        recipient_thread_id: Option<String>,
        recipient_path: String,
        other_recipient_paths: Vec<String>,
        content: String,
        #[serde(default)]
        content_parts: Vec<InterAgentDisplayContentPart>,
        trigger_turn: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CollabAgentToolCall {
        id: String,
        tool: CollabAgentTool,
        status: CollabAgentToolCallStatus,
        sender_thread_id: String,
        sender_path: String,
        receiver_thread_ids: Vec<String>,
        receiver_paths: Vec<String>,
        timeout_ms: Option<i64>,
        prompt: Option<String>,
        #[serde(default)]
        content_parts: Vec<InterAgentDisplayContentPart>,
        model: Option<String>,
        reasoning_effort: Option<ReasoningEffort>,
        agents_states: HashMap<String, CollabAgentState>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    CollabAgentStatusUpdate {
        id: String,
        sender_thread_id: Option<String>,
        sender_path: String,
        recipient_thread_id: Option<String>,
        recipient_path: String,
        lifecycle_status: CollabAgentState,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    WebSearch {
        id: String,
        query: String,
        action: Option<WebSearchAction>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ImageView { id: String, path: AbsolutePathBuf },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ImageGeneration {
        id: String,
        status: String,
        #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
        arguments: JsonValue,
        revised_prompt: Option<String>,
        result: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        saved_path: Option<AbsolutePathBuf>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        image_url: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    EnteredReviewMode { id: String, review: String },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ExitedReviewMode { id: String, review: String },
    #[serde(rename_all = "camelCase")]
    #[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
    ContextCompaction {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional))]
        summary: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        #[cfg_attr(feature = "schema-export", ts(optional, type = "number"))]
        created_at_ms: Option<i64>,
    },
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub struct HookPromptFragment {
    pub text: String,
    pub hook_run_id: String,
}

impl From<protocol::items::HookPromptFragment> for HookPromptFragment {
    fn from(value: protocol::items::HookPromptFragment) -> Self {
        Self {
            text: value.text,
            hook_run_id: value.hook_run_id,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub struct InjectedContextSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub id: Option<String>,
    #[serde(default = "default_injected_context_section_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub channel: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub placement: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub order: Option<u32>,
    pub label: String,
    pub text: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "deserialize_known_init_context_structured"
    )]
    #[cfg_attr(feature = "schema-export", ts(optional))]
    pub structured: Option<protocol::protocol::InitContextStructured>,
}

#[cfg(test)]
mod owned_tools_compat {
    use super::InjectedContextSection;
    use protocol::protocol::InitContextStructured;
    use serde::Deserialize;

    include!("../../../../protocol/src/test_fixtures/structured_tools_compat.rs");
}

fn default_injected_context_section_kind() -> String {
    "other".to_string()
}

fn deserialize_known_init_context_structured<'de, D>(
    deserializer: D,
) -> Result<Option<protocol::protocol::InitContextStructured>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    let Some(value) = value else {
        return Ok(None);
    };
    let Some(tag) = value.get("type").and_then(serde_json::Value::as_str) else {
        return Ok(None);
    };
    const KNOWN: &[&str] = &[
        "tools",
        "permissions",
        "apps",
        "skills",
        "workflows",
        "agents",
        "plugins",
        "agentRole",
        "environment",
        "multiAgentContext",
        "runtimeActivity",
    ];
    if !KNOWN.contains(&tag) {
        return Ok(None);
    }
    if tag == "tools" {
        // Keep the initial Value normalization, but skip outer tagged buffering.
        #[derive(Deserialize)]
        struct ToolsPayload {
            tools: Vec<protocol::protocol::InitContextToolFact>,
        }
        return serde_json::from_value::<ToolsPayload>(value)
            .map(|payload| {
                Some(protocol::protocol::InitContextStructured::Tools {
                    tools: payload.tools,
                })
            })
            .map_err(serde::de::Error::custom);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(serde::de::Error::custom)
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CollabAgentOperation {
    Unknown,
    SpawnAgent,
    SendMessage,
    FollowupTask,
    ChildCompletion,
}

impl From<CoreInterAgentOperation> for CollabAgentOperation {
    fn from(value: CoreInterAgentOperation) -> Self {
        match value {
            CoreInterAgentOperation::Unknown => Self::Unknown,
            CoreInterAgentOperation::SpawnAgent => Self::SpawnAgent,
            CoreInterAgentOperation::SendMessage => Self::SendMessage,
            CoreInterAgentOperation::FollowupTask => Self::FollowupTask,
            CoreInterAgentOperation::ChildCompletion => Self::ChildCompletion,
        }
    }
}

impl ThreadItem {
    pub fn id(&self) -> &str {
        match self {
            ThreadItem::UserMessage { id, .. }
            | ThreadItem::HookPrompt { id, .. }
            | ThreadItem::InjectedContext { id, .. }
            | ThreadItem::AgentMessage { id, .. }
            | ThreadItem::Plan { id, .. }
            | ThreadItem::Reasoning { id, .. }
            | ThreadItem::CommandExecution { id, .. }
            | ThreadItem::CodeModeCellNotification { id, .. }
            | ThreadItem::CommandExecutionNotification { id, .. }
            | ThreadItem::CommandWait { id, .. }
            | ThreadItem::CommandWriteStdin { id, .. }
            | ThreadItem::FileChange { id, .. }
            | ThreadItem::McpToolCall { id, .. }
            | ThreadItem::McpInput { id, .. }
            | ThreadItem::BuiltinToolCall { id, .. }
            | ThreadItem::DynamicToolCall { id, .. }
            | ThreadItem::EventDrivenToolCall { id, .. }
            | ThreadItem::EventDrivenTool { id, .. }
            | ThreadItem::EventCommandCall { id, .. }
            | ThreadItem::EventCommandEvent { id, .. }
            | ThreadItem::WorkflowRunProgress { id, .. }
            | ThreadItem::ThreadGoalUpdate { id, .. }
            | ThreadItem::ClientRecovery { id, .. }
            | ThreadItem::ModelStreamRecovery { id, .. }
            | ThreadItem::CollabAgentMessage { id, .. }
            | ThreadItem::CollabAgentToolCall { id, .. }
            | ThreadItem::CollabAgentStatusUpdate { id, .. }
            | ThreadItem::WebSearch { id, .. }
            | ThreadItem::ImageView { id, .. }
            | ThreadItem::ImageGeneration { id, .. }
            | ThreadItem::EnteredReviewMode { id, .. }
            | ThreadItem::ExitedReviewMode { id, .. }
            | ThreadItem::ContextCompaction { id, .. } => id,
        }
    }

    /// The item's own creation timestamp, when the projection knows it.
    ///
    /// Only display items that render a per-item clock carry this field; tool
    /// rows without it fall back to their turn lifecycle time on the client.
    pub fn created_at_ms(&self) -> Option<i64> {
        match self {
            ThreadItem::UserMessage { created_at_ms, .. }
            | ThreadItem::AgentMessage { created_at_ms, .. }
            | ThreadItem::Reasoning { created_at_ms, .. }
            | ThreadItem::CommandExecution { created_at_ms, .. }
            | ThreadItem::FileChange { created_at_ms, .. }
            | ThreadItem::McpToolCall { created_at_ms, .. }
            | ThreadItem::DynamicToolCall { created_at_ms, .. }
            | ThreadItem::CollabAgentMessage { created_at_ms, .. }
            | ThreadItem::ContextCompaction { created_at_ms, .. }
            | ThreadItem::McpInput { created_at_ms, .. } => *created_at_ms,
            _ => None,
        }
    }

    /// Stamp the item's own creation timestamp unless it is already set.
    ///
    /// The first known time wins so a later replay/merge pass cannot shift an
    /// item's clock.
    pub fn set_created_at_ms_if_absent(&mut self, value: Option<i64>) {
        // Older rollouts predate these timestamp fields, so they deserialize as
        // `0` (`#[serde(default)]`). Treat non-positive values as unknown so we
        // never render a bogus 1970 clock; the client then falls back to the
        // turn time.
        let Some(value) = value.filter(|value| *value > 0) else {
            return;
        };
        let slot = match self {
            ThreadItem::UserMessage { created_at_ms, .. }
            | ThreadItem::AgentMessage { created_at_ms, .. }
            | ThreadItem::Reasoning { created_at_ms, .. }
            | ThreadItem::CommandExecution { created_at_ms, .. }
            | ThreadItem::FileChange { created_at_ms, .. }
            | ThreadItem::McpToolCall { created_at_ms, .. }
            | ThreadItem::DynamicToolCall { created_at_ms, .. }
            | ThreadItem::CollabAgentMessage { created_at_ms, .. }
            | ThreadItem::ContextCompaction { created_at_ms, .. }
            | ThreadItem::McpInput { created_at_ms, .. } => created_at_ms,
            _ => return,
        };
        if slot.is_none() {
            *slot = Some(value);
        }
    }
}

pub(crate) fn assistant_message_thread_item(
    id: String,
    text: String,
    phase: Option<MessagePhase>,
    memory_citation: Option<MemoryCitation>,
) -> ThreadItem {
    ThreadItem::AgentMessage {
        id,
        text,
        phase,
        memory_citation,
        created_at_ms: None,
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub struct ThreadWorkflowRunProgressEvent {
    pub run_id: String,
    pub workflow_id: String,
    #[cfg_attr(feature = "schema-export", ts(type = "unknown"))]
    pub status: JsonValue,
    pub runner_status: String,
    pub kind: ThreadWorkflowRunProgressKind,
    pub message: String,
    #[cfg_attr(feature = "schema-export", ts(type = "number"))]
    pub updated_at: i64,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum ThreadWorkflowRunProgressKind {
    Started,
    Resumed,
    Completed,
    Failed,
    Aborted,
}

impl From<CoreWorkflowRunProgressEvent> for ThreadWorkflowRunProgressEvent {
    fn from(value: CoreWorkflowRunProgressEvent) -> Self {
        Self {
            run_id: value.run_id,
            workflow_id: value.workflow_id,
            status: value.status,
            runner_status: value.runner_status,
            kind: value.kind.into(),
            message: value.message,
            updated_at: value.updated_at,
        }
    }
}

impl From<CoreWorkflowRunProgressKind> for ThreadWorkflowRunProgressKind {
    fn from(value: CoreWorkflowRunProgressKind) -> Self {
        match value {
            CoreWorkflowRunProgressKind::Started => Self::Started,
            CoreWorkflowRunProgressKind::Resumed => Self::Resumed,
            CoreWorkflowRunProgressKind::Completed => Self::Completed,
            CoreWorkflowRunProgressKind::Failed => Self::Failed,
            CoreWorkflowRunProgressKind::Aborted => Self::Aborted,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(
    feature = "schema-export",
    schemars(rename = "ThreadEventCommandEventKind")
)]
#[cfg_attr(feature = "schema-export", ts(rename = "ThreadEventCommandEventKind"))]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum EventCommandEventKind {
    Output,
    Exited,
    Cancelled,
    FailedToStart,
}

impl From<CoreEventCommandEventKind> for EventCommandEventKind {
    fn from(value: CoreEventCommandEventKind) -> Self {
        match value {
            CoreEventCommandEventKind::Output => Self::Output,
            CoreEventCommandEventKind::Exited => Self::Exited,
            CoreEventCommandEventKind::Cancelled => Self::Cancelled,
            CoreEventCommandEventKind::FailedToStart => Self::FailedToStart,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(tag = "type", rename_all = "camelCase"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum WebSearchAction {
    Search {
        query: Option<String>,
        queries: Option<Vec<String>>,
    },
    OpenPage {
        url: Option<String>,
    },
    FindInPage {
        url: Option<String>,
        pattern: Option<String>,
    },
    #[serde(other)]
    Other,
}

impl From<protocol::models::WebSearchAction> for WebSearchAction {
    fn from(value: protocol::models::WebSearchAction) -> Self {
        match value {
            protocol::models::WebSearchAction::Search { query, queries } => {
                WebSearchAction::Search { query, queries }
            }
            protocol::models::WebSearchAction::OpenPage { url } => {
                WebSearchAction::OpenPage { url }
            }
            protocol::models::WebSearchAction::FindInPage { url, pattern } => {
                WebSearchAction::FindInPage { url, pattern }
            }
            protocol::models::WebSearchAction::Other => WebSearchAction::Other,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CommandExecutionStatus {
    InProgress,
    Completed,
    Failed,
    Declined,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum CommandExecutionNotifyOn {
    Output,
    Exit,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum CommandExecutionNotificationKind {
    Output,
    Exit,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum CommandWaitStatus {
    Running,
    Completed,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum CommandWaitNotificationKind {
    Output,
    Exit,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum ThreadGoalUpdateAction {
    Created,
    Updated,
    Paused,
    Resumed,
    BudgetLimited,
    Completed,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "schema-export", ts(export))]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(rename_all = "camelCase"))]
pub enum ThreadGoalUpdateSource {
    ModelTool,
    Client,
    System,
}

impl From<CoreThreadGoalUpdateEventAction> for ThreadGoalUpdateAction {
    fn from(value: CoreThreadGoalUpdateEventAction) -> Self {
        match value {
            CoreThreadGoalUpdateEventAction::Created => Self::Created,
            CoreThreadGoalUpdateEventAction::Updated => Self::Updated,
            CoreThreadGoalUpdateEventAction::Paused => Self::Paused,
            CoreThreadGoalUpdateEventAction::Resumed => Self::Resumed,
            CoreThreadGoalUpdateEventAction::BudgetLimited => Self::BudgetLimited,
            CoreThreadGoalUpdateEventAction::Completed => Self::Completed,
        }
    }
}

impl From<CoreThreadGoalUpdateEventSource> for ThreadGoalUpdateSource {
    fn from(value: CoreThreadGoalUpdateEventSource) -> Self {
        match value {
            CoreThreadGoalUpdateEventSource::ModelTool => Self::ModelTool,
            CoreThreadGoalUpdateEventSource::Client => Self::Client,
            CoreThreadGoalUpdateEventSource::System => Self::System,
        }
    }
}

impl From<CoreExecCommandStatus> for CommandExecutionStatus {
    fn from(value: CoreExecCommandStatus) -> Self {
        Self::from(&value)
    }
}

impl From<&CoreExecCommandStatus> for CommandExecutionStatus {
    fn from(value: &CoreExecCommandStatus) -> Self {
        match value {
            CoreExecCommandStatus::Completed => CommandExecutionStatus::Completed,
            CoreExecCommandStatus::Failed => CommandExecutionStatus::Failed,
            CoreExecCommandStatus::Declined => CommandExecutionStatus::Declined,
        }
    }
}

camel_case_enum_from_core! {
    #[derive(Default)]
    pub enum CommandExecutionSource from CoreExecCommandSource {
        #[default]
        Agent,
        UserShell,
        UnifiedExecStartup,
        UnifiedExecInteraction,
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CollabAgentTool {
    SpawnAgent,
    SendInput,
    ResumeAgent,
    Wait,
    ListAgents,
    CloseAgent,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct FileUpdateChange {
    pub path: String,
    pub kind: PatchChangeKind,
    pub diff: String,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(tag = "type"))]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum PatchChangeKind {
    Add,
    Delete,
    Update { move_path: Option<PathBuf> },
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum PatchApplyStatus {
    InProgress,
    Completed,
    Failed,
    Declined,
}

impl From<CorePatchApplyStatus> for PatchApplyStatus {
    fn from(value: CorePatchApplyStatus) -> Self {
        Self::from(&value)
    }
}

impl From<&CorePatchApplyStatus> for PatchApplyStatus {
    fn from(value: &CorePatchApplyStatus) -> Self {
        match value {
            CorePatchApplyStatus::Completed => PatchApplyStatus::Completed,
            CorePatchApplyStatus::Failed => PatchApplyStatus::Failed,
            CorePatchApplyStatus::Declined => PatchApplyStatus::Declined,
        }
    }
}

impl From<CoreMcpToolCallStatus> for McpToolCallStatus {
    fn from(value: CoreMcpToolCallStatus) -> Self {
        match value {
            CoreMcpToolCallStatus::InProgress => McpToolCallStatus::InProgress,
            CoreMcpToolCallStatus::Completed => McpToolCallStatus::Completed,
            CoreMcpToolCallStatus::Failed => McpToolCallStatus::Failed,
        }
    }
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum McpToolCallStatus {
    InProgress,
    Completed,
    Failed,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum DynamicToolCallStatus {
    InProgress,
    Completed,
    Failed,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub enum CollabAgentToolCallStatus {
    InProgress,
    Completed,
    Failed,
}

#[cfg_attr(feature = "schema-export", derive(JsonSchema, TS))]
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "schema-export", ts(export))]
pub struct CollabAgentState {
    pub path: Option<String>,
    pub agent_nickname: Option<String>,
    pub agent_role: Option<String>,
    pub lifecycle_status: ThreadLifecycleStatus,
    pub message: Option<String>,
}

impl From<CoreAgentStatus> for CollabAgentState {
    fn from(value: CoreAgentStatus) -> Self {
        Self::from(core_agent_status_to_lifecycle_status(value))
    }
}

impl From<ThreadLifecycleStatus> for CollabAgentState {
    fn from(lifecycle_status: ThreadLifecycleStatus) -> Self {
        let message = match &lifecycle_status {
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Completed { last_agent_message },
            } => last_agent_message.clone(),
            ThreadLifecycleStatus::Final {
                result: ThreadLifecycleFinalStatus::Errored { message },
            }
            | ThreadLifecycleStatus::SystemError { message } => message.clone(),
            _ => None,
        };
        Self {
            path: None,
            agent_nickname: None,
            agent_role: None,
            lifecycle_status,
            message,
        }
    }
}

fn core_agent_status_to_lifecycle_status(status: CoreAgentStatus) -> ThreadLifecycleStatus {
    match status {
        CoreAgentStatus::PendingInit => ThreadLifecycleStatus::Initializing,
        CoreAgentStatus::Running => ThreadLifecycleStatus::Active {
            active_flags: Vec::new(),
        },
        CoreAgentStatus::Interrupted => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Interrupted,
        },
        CoreAgentStatus::Completed(last_agent_message) => {
            ThreadLifecycleStatus::completed(last_agent_message)
        }
        CoreAgentStatus::Errored(message) => ThreadLifecycleStatus::errored(Some(message)),
        CoreAgentStatus::Shutdown => ThreadLifecycleStatus::Final {
            result: ThreadLifecycleFinalStatus::Shutdown,
        },
        CoreAgentStatus::NotFound => ThreadLifecycleStatus::NotLoaded,
    }
}
