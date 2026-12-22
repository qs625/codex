use apply_patch::ApplyPatchAction;
use apply_patch::ApplyPatchFileChange;
use sandboxing_api::ApplyPatchEnvironment;
use sandboxing_api::get_platform_sandbox;
use utils_absolute_path::AbsolutePathBuf;
use command_service_api::ExecApprovalRequirement;
use protocol::config_types::WindowsSandboxLevel;
use protocol::error::ProtocolErr;
use protocol::models::AdditionalPermissionProfile;
use protocol::models::PermissionProfile;
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::protocol::AskForApproval;
use protocol::protocol::BuiltinToolCallDisplayEvent;
use protocol::protocol::BuiltinToolCallStatus;
use protocol::protocol::EventMsg;
use protocol::protocol::FileChange;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCall;
use tool_service_api::ToolPayload;

use crate::output::FunctionToolOutput;

pub(crate) fn function_arguments(call: &ToolCall) -> Result<String, FunctionCallError> {
    match &call.payload {
        ToolPayload::Function { arguments } => Ok(arguments.clone()),
        _ => Err(FunctionCallError::RespondToModel(format!(
            "{} received unsupported payload",
            call.tool_name
        ))),
    }
}

pub(crate) fn function_tool_json_output<T>(
    value: &T,
    tool_name: &str,
) -> Result<FunctionToolOutput, FunctionCallError>
where
    T: Serialize,
{
    serde_json::to_string(value)
        .map(|text| FunctionToolOutput::from_text(text, Some(true)))
        .map_err(|err| {
            FunctionCallError::Fatal(format!("failed to serialize {tool_name} result: {err}"))
        })
}

#[derive(Debug)]
pub(crate) enum ToolError {
    Rejected(String),
    Codex(ProtocolErr),
}

pub(crate) struct ApplyPatchRequest {
    pub(crate) environment: Arc<dyn ApplyPatchEnvironment>,
    pub(crate) action: ApplyPatchAction,
    pub(crate) file_paths: Vec<AbsolutePathBuf>,
    pub(crate) changes: HashMap<PathBuf, FileChange>,
    pub(crate) exec_approval_requirement: ExecApprovalRequirement,
    pub(crate) additional_permissions: Option<AdditionalPermissionProfile>,
    pub(crate) permissions_preapproved: bool,
}

pub(crate) struct ApplyPatchRuntimeInvocation {
    pub(crate) action: ApplyPatchAction,
    pub(crate) auto_approved: bool,
    pub(crate) exec_approval_requirement: ExecApprovalRequirement,
}

pub(crate) enum ApplyPatchPlan {
    DelegateToRuntime(ApplyPatchRuntimeInvocation),
    Reject { reason: String },
}

enum SafetyCheck {
    AutoApprove { user_explicitly_approved: bool },
    AskUser,
    Reject { reason: String },
}

pub(crate) fn should_bypass_approval(policy: AskForApproval, already_approved: bool) -> bool {
    already_approved || matches!(policy, AskForApproval::Never)
}

/// Deserializes a function-call payload into `T`, reporting failures to the model.
pub(crate) fn parse_tool_arguments<T>(call: &ToolCall) -> Result<T, FunctionCallError>
where
    T: for<'de> Deserialize<'de>,
{
    serde_json::from_str(call.function_arguments()?).map_err(|err| {
        FunctionCallError::RespondToModel(format!(
            "failed to parse {} arguments: {err}",
            call.tool_name
        ))
    })
}

pub(crate) fn parse_function_arguments<T>(arguments: &str) -> Result<T, FunctionCallError>
where
    T: serde::de::DeserializeOwned,
{
    serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })
}

pub(crate) fn parse_function_arguments_with_base_path<T>(
    arguments: &str,
    base_path: &AbsolutePathBuf,
) -> Result<T, FunctionCallError>
where
    T: serde::de::DeserializeOwned,
{
    let _guard = utils_absolute_path::AbsolutePathBufGuard::new(base_path);
    parse_function_arguments(arguments)
}

pub(crate) fn now_unix_timestamp_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

pub(crate) fn builtin_tool_call_display_event(
    session: &dyn thread_service_api::ThreadContextCapability,
    turn: &dyn thread_service_api::ThreadRuntimeCapability,
    id: &str,
    tool: &str,
    arguments: serde_json::Value,
    status: BuiltinToolCallStatus,
    output: Option<serde_json::Value>,
) -> EventMsg {
    let event = BuiltinToolCallDisplayEvent {
        thread_id: session.conversation_id(),
        turn_id: turn.runtime_turn_id_str().to_string(),
        id: id.to_string(),
        tool: tool.to_string(),
        arguments,
        status,
        output,
        lifecycle_at_ms: now_unix_timestamp_ms(),
    };
    match status {
        BuiltinToolCallStatus::InProgress => EventMsg::BuiltinToolCallStarted(event),
        BuiltinToolCallStatus::Completed | BuiltinToolCallStatus::Failed => {
            EventMsg::BuiltinToolCallCompleted(event)
        }
    }
}

pub(crate) struct ToolDisplayLifecycle<'a> {
    session: &'a dyn thread_service_api::ThreadContextCapability,
    turn: &'a dyn thread_service_api::ThreadRuntimeCapability,
    item_id: String,
    tool: &'static str,
    arguments: serde_json::Value,
}

impl<'a> ToolDisplayLifecycle<'a> {
    pub(crate) fn new(
        session: &'a dyn thread_service_api::ThreadContextCapability,
        turn: &'a dyn thread_service_api::ThreadRuntimeCapability,
        item_id: String,
        tool: &'static str,
        arguments: serde_json::Value,
    ) -> Self {
        Self {
            session,
            turn,
            item_id,
            tool,
            arguments,
        }
    }

    pub(crate) async fn started(&self, output: Option<serde_json::Value>) {
        self.emit(BuiltinToolCallStatus::InProgress, output).await;
    }

    pub(crate) async fn completed(&self, output: Option<serde_json::Value>) {
        self.emit(BuiltinToolCallStatus::Completed, output).await;
    }

    pub(crate) async fn failed(&self, output: serde_json::Value) {
        self.emit(BuiltinToolCallStatus::Failed, Some(output)).await;
    }

    async fn emit(&self, status: BuiltinToolCallStatus, output: Option<serde_json::Value>) {
        self.session
            .emit_event(self.turn, self.event(status, output))
            .await;
    }

    pub(crate) fn event(
        &self,
        status: BuiltinToolCallStatus,
        output: Option<serde_json::Value>,
    ) -> EventMsg {
        builtin_tool_call_display_event(
            self.session,
            self.turn,
            &self.item_id,
            self.tool,
            self.arguments.clone(),
            status,
            output,
        )
    }
}

#[cfg(test)]
pub(crate) fn computer_act_input_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "properties": {
            "scopeRef": {"type": "string"},
            "action": {"type": "object", "additionalProperties": true},
            "actions": {
                "type": "array",
                "items": {"type": "object", "additionalProperties": true},
                "minItems": 1,
                "maxItems": 16
            }
        },
        "required": ["scopeRef"],
        "additionalProperties": false
    })
}

pub(crate) fn plan_apply_patch(
    action: ApplyPatchAction,
    policy: AskForApproval,
    permission_profile: &PermissionProfile,
    file_system_sandbox_policy: &FileSystemSandboxPolicy,
    cwd: &AbsolutePathBuf,
    windows_sandbox_level: WindowsSandboxLevel,
) -> ApplyPatchPlan {
    match assess_patch_safety(
        &action,
        policy,
        permission_profile,
        file_system_sandbox_policy,
        cwd,
        windows_sandbox_level,
    ) {
        SafetyCheck::AutoApprove {
            user_explicitly_approved,
            ..
        } => ApplyPatchPlan::DelegateToRuntime(ApplyPatchRuntimeInvocation {
            action,
            auto_approved: !user_explicitly_approved,
            exec_approval_requirement: ExecApprovalRequirement::Skip {
                bypass_sandbox: false,
                proposed_execpolicy_amendment: None,
            },
        }),
        SafetyCheck::AskUser => ApplyPatchPlan::DelegateToRuntime(ApplyPatchRuntimeInvocation {
            action,
            auto_approved: false,
            exec_approval_requirement: ExecApprovalRequirement::NeedsApproval {
                reason: None,
                proposed_execpolicy_amendment: None,
            },
        }),
        SafetyCheck::Reject { reason } => ApplyPatchPlan::Reject { reason },
    }
}

pub(crate) fn convert_apply_patch_to_protocol(
    action: &ApplyPatchAction,
) -> HashMap<PathBuf, FileChange> {
    let mut result = HashMap::with_capacity(action.changes().len());
    for (path, change) in action.changes() {
        let protocol_change = match change {
            ApplyPatchFileChange::Add { content, .. } => FileChange::Add {
                content: content.clone(),
            },
            ApplyPatchFileChange::Delete { content } => FileChange::Delete {
                content: content.clone(),
            },
            ApplyPatchFileChange::Update {
                unified_diff,
                move_path,
                new_content: _,
            } => FileChange::Update {
                unified_diff: unified_diff.clone(),
                move_path: move_path.clone(),
            },
        };
        result.insert(path.to_path_buf(), protocol_change);
    }
    result
}

fn assess_patch_safety(
    action: &ApplyPatchAction,
    policy: AskForApproval,
    permission_profile: &PermissionProfile,
    file_system_sandbox_policy: &FileSystemSandboxPolicy,
    cwd: &AbsolutePathBuf,
    windows_sandbox_level: WindowsSandboxLevel,
) -> SafetyCheck {
    if action.is_empty() {
        return SafetyCheck::Reject {
            reason: "empty patch".to_string(),
        };
    }

    match policy {
        AskForApproval::OnFailure
        | AskForApproval::Never
        | AskForApproval::OnRequest
        | AskForApproval::Granular(_) => {}
        AskForApproval::UnlessTrusted => {
            return SafetyCheck::AskUser;
        }
    }

    let rejects_sandbox_approval = matches!(policy, AskForApproval::Never)
        || matches!(
            policy,
            AskForApproval::Granular(granular_config) if !granular_config.sandbox_approval
        );

    if is_write_patch_constrained_to_writable_paths(action, file_system_sandbox_policy, cwd)
        || matches!(policy, AskForApproval::OnFailure)
    {
        if matches!(
            permission_profile,
            PermissionProfile::Disabled | PermissionProfile::External { .. }
        ) {
            SafetyCheck::AutoApprove {
                user_explicitly_approved: false,
            }
        } else {
            match get_platform_sandbox(windows_sandbox_level != WindowsSandboxLevel::Disabled) {
                Some(_sandbox_type) => SafetyCheck::AutoApprove {
                    user_explicitly_approved: false,
                },
                None => {
                    if rejects_sandbox_approval {
                        SafetyCheck::Reject {
                            reason: patch_rejection_reason(
                                permission_profile,
                                file_system_sandbox_policy,
                                cwd,
                            )
                            .to_string(),
                        }
                    } else {
                        SafetyCheck::AskUser
                    }
                }
            }
        }
    } else if rejects_sandbox_approval {
        SafetyCheck::Reject {
            reason: patch_rejection_reason(permission_profile, file_system_sandbox_policy, cwd)
                .to_string(),
        }
    } else {
        SafetyCheck::AskUser
    }
}

fn patch_rejection_reason(
    permission_profile: &PermissionProfile,
    file_system_sandbox_policy: &FileSystemSandboxPolicy,
    cwd: &AbsolutePathBuf,
) -> &'static str {
    match permission_profile {
        PermissionProfile::Managed { .. }
            if !file_system_sandbox_policy.has_full_disk_write_access()
                && file_system_sandbox_policy
                    .get_writable_roots_with_cwd(cwd.as_path())
                    .is_empty() =>
        {
            "writing is blocked by read-only sandbox; rejected by user approval settings"
        }
        PermissionProfile::Managed { .. }
        | PermissionProfile::Disabled
        | PermissionProfile::External { .. } => {
            "writing outside of the project; rejected by user approval settings"
        }
    }
}

fn is_write_patch_constrained_to_writable_paths(
    action: &ApplyPatchAction,
    file_system_sandbox_policy: &FileSystemSandboxPolicy,
    cwd: &AbsolutePathBuf,
) -> bool {
    fn normalize(path: &Path) -> PathBuf {
        let mut out = PathBuf::new();
        for comp in path.components() {
            match comp {
                Component::ParentDir => {
                    out.pop();
                }
                Component::CurDir => {}
                other => out.push(other.as_os_str()),
            }
        }
        out
    }

    let is_path_writable = |path: &Path| {
        let abs = if path.is_absolute() {
            path.to_path_buf()
        } else {
            cwd.join(path).to_path_buf()
        };
        file_system_sandbox_policy.can_write_path_with_cwd(&normalize(&abs), cwd)
    };

    for (path, change) in action.changes() {
        match change {
            ApplyPatchFileChange::Add { .. } | ApplyPatchFileChange::Delete { .. } => {
                if !is_path_writable(path) {
                    return false;
                }
            }
            ApplyPatchFileChange::Update { move_path, .. } => {
                if !is_path_writable(path) {
                    return false;
                }
                if let Some(dest) = move_path
                    && !is_path_writable(dest)
                {
                    return false;
                }
            }
        }
    }
    true
}
