use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use crate::planning::CommandToolOptions;
use crate::planning::ToolName;
use crate::planning::ToolSpec;
use crate::planning::create_exec_command_tool_with_environment_id;
use codex_approval_service_api::ApprovalServiceApi;
use codex_approval_service_api::ApprovalSessionCapability;
use codex_approval_service_api::ExecCommandApprovalDispatch;
use codex_approval_service_api::ExecCommandApprovalKey;
use codex_approval_service_api::ExecCommandApprovalOutcome;
use codex_approval_service_api::ExecCommandApprovalRequirement;
use command_service_api::CommandServiceApi;
use command_service_api::ExecCommandApprovalMode;
use command_service_api::ExecCommandArgs;
use command_service_api::ExecCommandRunOutput;
use command_service_api::ExecCommandRunRequest;
use command_service_api::ExecCommandTerminalSize;
use command_service_api::UnifiedExecError;
use command_service_api::generate_chunk_id;
use command_service_api::resolve_max_tokens;
use command_service_api::resolve_output_notification_interval_ms;
use permissions_service_api::ExecPolicyApprovalRequest;
use permissions_service_api::PermissionsServiceApi;
use protocol::openai_models::ConfigShellToolType;
use protocol::protocol::AskForApproval;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use thread_service_api::SharedToolTurnDiffTracker;
use thread_service_api::ThreadContextCapability;
use thread_service_api::ThreadRuntimeCapability;
use tool_service_api::AnyToolResult;
use tool_service_api::ErasedToolArgumentDiffConsumer;
use tool_service_api::FunctionCallError;
use tool_service_api::HookToolName;
use tool_service_api::PostToolUsePayload;
use tool_service_api::ToolCall;
use tool_service_api::ToolOutput;

use crate::context::TypedToolSpecRequest;
use crate::domains::apply_patch::apply_granted_permissions_from_grants;
use crate::domains::apply_patch::implicit_granted_permissions;
use crate::domains::apply_patch::intercept_apply_patch;
use crate::domains::apply_patch::normalize_and_validate_additional_permissions;
use crate::output::ExecCommandToolOutput;

const EXEC_COMMAND_TOOL_NAME: &str = "exec_command";
const LEGACY_SHELL_COMMAND_TOOL_NAME: &str = "shell_command";

// This domain owns the `exec_command` tool. The underlying config enum still
// uses historical shell-oriented names, but there is no separate legacy shell
// tool anymore.
pub(crate) fn specs(request: &TypedToolSpecRequest<'_>) -> Vec<ToolSpec> {
    if !request.config.environment_mode.has_environment() {
        return Vec::new();
    }

    match request.config.shell_type {
        ConfigShellToolType::Disabled => Vec::new(),
        ConfigShellToolType::UnifiedExec
        | ConfigShellToolType::Default
        | ConfigShellToolType::Local
        | ConfigShellToolType::ShellCommand => {
            let options = CommandToolOptions {
                allow_login_shell: request.config.allow_login_shell,
                exec_permission_approvals_enabled: request.config.exec_permission_approvals_enabled,
            };
            vec![create_exec_command_tool_with_environment_id(
                options,
                matches!(
                    request.config.environment_mode,
                    crate::planning::ToolEnvironmentMode::Multiple
                ),
            )]
        }
    }
}

pub(crate) fn owns_tool_name(_request: &TypedToolSpecRequest<'_>, tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            EXEC_COMMAND_TOOL_NAME | LEGACY_SHELL_COMMAND_TOOL_NAME
        )
}

pub(crate) fn create_diff_consumer(
    _request: &TypedToolSpecRequest<'_>,
    _tool_name: &ToolName,
) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
    None
}

pub(crate) fn supports_parallel(_request: &TypedToolSpecRequest<'_>, _call: &ToolCall) -> bool {
    false
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn dispatch(
    approval_api: Arc<dyn ApprovalServiceApi>,
    command_service_api: Arc<dyn CommandServiceApi>,
    permissions_api: Arc<dyn PermissionsServiceApi>,
    approval_session: Arc<dyn ApprovalSessionCapability>,
    session: Arc<dyn ThreadContextCapability>,
    command_state: Arc<dyn command_service_api::CommandServiceSessionState>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    _tracker: SharedToolTurnDiffTracker,
    display_item_id: String,
    call: ToolCall,
) -> Result<AnyToolResult, FunctionCallError> {
    if !is_exec_command_tool_name(&call.tool_name) {
        return Err(FunctionCallError::Fatal(format!(
            "unsupported exec_command tool {}",
            call.tool_name
        )));
    }

    let output = dispatch_exec_command(
        approval_api,
        command_service_api,
        permissions_api,
        approval_session,
        session,
        command_state,
        turn,
        &display_item_id,
        &call,
    )
    .await?;
    let post_tool_use_payload =
        post_unified_exec_tool_use_payload(&call.call_id, &call.payload, &output);
    Ok(AnyToolResult {
        call_id: call.call_id,
        payload: call.payload,
        result: Box::new(output),
        post_tool_use_payload,
    })
}

#[allow(clippy::too_many_arguments)]
async fn dispatch_exec_command(
    approval_api: Arc<dyn ApprovalServiceApi>,
    command_service_api: Arc<dyn CommandServiceApi>,
    permissions_api: Arc<dyn PermissionsServiceApi>,
    approval_session: Arc<dyn ApprovalSessionCapability>,
    session: Arc<dyn ThreadContextCapability>,
    command_state: Arc<dyn command_service_api::CommandServiceSessionState>,
    turn: Arc<dyn ThreadRuntimeCapability>,
    display_item_id: &str,
    call: &ToolCall,
) -> Result<ExecCommandToolOutput, FunctionCallError> {
    let arguments = call.function_arguments()?;
    let arguments = normalize_exec_command_arguments(&call.tool_name, arguments)?;
    let environment_args: ExecCommandEnvironmentArgs = parse_arguments(&arguments)?;
    let turn_capability = turn.as_ref();
    let Some(turn_environment) = turn_capability.resolve_exec_command_environment(
        environment_args.environment_id.as_deref(),
        environment_args.workdir.as_deref(),
    )?
    else {
        return Err(FunctionCallError::RespondToModel(
            "unified exec is unavailable in this session".to_string(),
        ));
    };
    let cwd = turn_environment.cwd.clone();
    let args: ExecCommandArgs = parse_arguments_with_base_path(&arguments, &cwd)?;
    let hook_command = args.cmd.clone();
    turn_capability
        .maybe_emit_implicit_skill_invocation(&hook_command, &cwd)
        .await;

    let model_shell = args
        .shell
        .as_deref()
        .map(|shell| turn_capability.resolve_model_shell(Path::new(shell)));
    let resolved_command = turn_capability
        .resolve_exec_command(&args.cmd, args.login, model_shell.as_ref())
        .map_err(FunctionCallError::RespondToModel)?;
    let command = resolved_command.command;
    let command_for_display = codex_shell_utils::parse_command::shlex_join(&command);

    let ExecCommandArgs {
        tty,
        initial_wait_ms,
        notify_on,
        output_notification_interval_ms,
        max_output_tokens,
        sandbox_permissions,
        additional_permissions,
        justification,
        prefix_rule,
        ..
    } = args;
    let output_notification_interval =
        output_notification_interval_from_args(output_notification_interval_ms)?;
    let max_output_tokens =
        effective_max_output_tokens(max_output_tokens, turn_capability.truncation_policy());

    let exec_permission_approvals_enabled = turn_capability.exec_permission_approvals_enabled();
    let requested_additional_permissions = additional_permissions.clone();
    let grants = approval_session.tool_permission_grants(turn_capability).await;
    let effective_additional_permissions = apply_granted_permissions_from_grants(
        grants.session,
        grants.turn,
        cwd.as_path(),
        sandbox_permissions,
        additional_permissions,
    );
    let additional_permissions_allowed = exec_permission_approvals_enabled
        || (turn_capability.request_permissions_tool_enabled()
            && effective_additional_permissions.permissions_preapproved);

    if effective_additional_permissions
        .sandbox_permissions
        .requests_sandbox_override()
        && !effective_additional_permissions.permissions_preapproved
        && !matches!(turn_capability.approval_policy(), AskForApproval::OnRequest)
    {
        let approval_policy = turn_capability.approval_policy();
        return Err(FunctionCallError::RespondToModel(format!(
            "approval policy is {approval_policy:?}; reject command — you cannot ask for escalated permissions if the approval policy is {approval_policy:?}"
        )));
    }

    let normalized_additional_permissions = implicit_granted_permissions(
        sandbox_permissions,
        requested_additional_permissions.as_ref(),
        &effective_additional_permissions,
    )
    .map_or_else(
        || {
            normalize_and_validate_additional_permissions(
                additional_permissions_allowed,
                turn_capability.approval_policy(),
                effective_additional_permissions.sandbox_permissions,
                effective_additional_permissions
                    .additional_permissions
                    .clone(),
                effective_additional_permissions.permissions_preapproved,
                &cwd,
            )
        },
        |permissions| Ok(Some(permissions)),
    )
    .map_err(FunctionCallError::RespondToModel)?;

    let exec_policy = turn_capability.current_exec_policy();
    let exec_approval_requirement = permissions_api
        .create_exec_approval_requirement(
            exec_policy.as_ref(),
            ExecPolicyApprovalRequest {
                command: &command,
                approval_policy: turn_capability.approval_policy(),
                permission_profile: turn_capability.permission_profile(),
                file_system_sandbox_policy: &turn_capability.file_system_sandbox_policy(),
                sandbox_cwd: turn_environment.sandbox_cwd.as_path(),
                sandbox_permissions: if effective_additional_permissions.permissions_preapproved {
                    protocol::models::SandboxPermissions::UseDefault
                } else {
                    effective_additional_permissions.sandbox_permissions
                },
                prefix_rule: prefix_rule.clone(),
            },
        )
        .await;

    if let Some(output) = intercept_apply_patch(
        approval_api.clone(),
        approval_session.clone(),
        turn.clone(),
        None,
        &command,
        &cwd,
        turn_environment.apply_patch_environment.clone(),
        &call.call_id,
        display_item_id,
        EXEC_COMMAND_TOOL_NAME,
    )
    .await?
    {
        return Ok(ExecCommandToolOutput {
            event_call_id: String::new(),
            chunk_id: String::new(),
            wall_time: std::time::Duration::ZERO,
            raw_output: output.into_text().into_bytes(),
            max_output_tokens: Some(max_output_tokens),
            process_id: None,
            exit_code: None,
            original_token_count: None,
            hook_command: None,
        });
    }

    let approval_outcome = approval_api
        .request_exec_command_approval(ExecCommandApprovalDispatch {
            session: approval_session.clone(),
            turn: turn.clone(),
            call_id: call.call_id.clone(),
            display_item_id: display_item_id.to_string(),
            command: command.clone(),
            hook_command: hook_command.clone(),
            cwd: cwd.clone().into_path_buf(),
            reason: None,
            justification: justification.clone(),
            sandbox_permissions: effective_additional_permissions.sandbox_permissions,
            additional_permissions: normalized_additional_permissions.clone(),
            tty,
            exec_approval_requirement: match exec_approval_requirement.clone() {
                command_service_api::ExecApprovalRequirement::Skip {
                    bypass_sandbox,
                    proposed_execpolicy_amendment,
                } => ExecCommandApprovalRequirement::Skip {
                    bypass_sandbox,
                    proposed_execpolicy_amendment,
                },
                command_service_api::ExecApprovalRequirement::NeedsApproval {
                    reason,
                    proposed_execpolicy_amendment,
                } => ExecCommandApprovalRequirement::NeedsApproval {
                    reason,
                    proposed_execpolicy_amendment,
                },
                command_service_api::ExecApprovalRequirement::Forbidden { reason } => {
                    ExecCommandApprovalRequirement::Forbidden { reason }
                }
            },
            approval_keys: vec![ExecCommandApprovalKey {
                command: codex_shell_utils::canonicalize_command_for_approval(&command),
                cwd: cwd.clone(),
                tty,
                sandbox_permissions: effective_additional_permissions.sandbox_permissions,
                additional_permissions: normalized_additional_permissions.clone(),
            }],
            network_approval_context: None,
        })
        .await
        .map_err(FunctionCallError::RespondToModel)?;

    turn_capability.emit_unified_exec_tty_metric(tty);
    let process_id = command_state.allocate_process_id().await;
    let terminal_size =
        terminal_size_for_exec_command(tty, turn_capability.preferred_terminal_size());
    let run_request = ExecCommandRunRequest {
        command,
        shell_type: resolved_command.shell_type,
        hook_command: hook_command.clone(),
        process_id,
        yield_time_ms: initial_wait_ms
            .unwrap_or(command_service_api::DEFAULT_EXEC_INITIAL_WAIT_MS),
        max_output_tokens: Some(max_output_tokens),
        cwd,
        sandbox_cwd: turn_environment.sandbox_cwd,
        environment: turn_environment.environment,
        tty,
        terminal_size,
        sandbox_permissions: effective_additional_permissions.sandbox_permissions,
        additional_permissions: normalized_additional_permissions,
        additional_permissions_preapproved: effective_additional_permissions
            .permissions_preapproved,
        justification,
        prefix_rule,
        notify_on: notify_on.into(),
        output_notification_interval,
        approval_mode: match approval_outcome {
            ExecCommandApprovalOutcome::ContinueInRuntime => {
                ExecCommandApprovalMode::ContinueInRuntime
            }
            ExecCommandApprovalOutcome::Preapproved => ExecCommandApprovalMode::AlreadyApproved,
        },
        exec_approval_requirement,
    };
    match command_service_api
        .run_exec_command(
            Arc::clone(&session),
            approval_session,
            Arc::clone(&command_state),
            Arc::clone(&turn),
            call.call_id.clone(),
            display_item_id.to_string(),
            run_request,
        )
        .await
    {
        Ok(response) => Ok(exec_command_tool_output_from_run_output(response)),
        Err(UnifiedExecError::SandboxDenied { output, .. }) => {
            let output_text = output.aggregated_output.text;
            let original_token_count =
                codex_utils_output_truncation::approx_token_count(&output_text);
            Ok(ExecCommandToolOutput {
                event_call_id: call.call_id.clone(),
                chunk_id: generate_chunk_id(),
                wall_time: output.duration,
                raw_output: output_text.into_bytes(),
                max_output_tokens: Some(max_output_tokens),
                process_id: None,
                exit_code: Some(output.exit_code),
                original_token_count: Some(original_token_count),
                hook_command: Some(hook_command),
            })
        }
        Err(err) => Err(FunctionCallError::RespondToModel(format!(
            "exec_command failed for `{command_for_display}`: {err:?}"
        ))),
    }
}

fn is_exec_command_tool_name(tool_name: &ToolName) -> bool {
    tool_name.namespace.is_none()
        && matches!(
            tool_name.name.as_str(),
            EXEC_COMMAND_TOOL_NAME | LEGACY_SHELL_COMMAND_TOOL_NAME
        )
}

fn normalize_exec_command_arguments<'a>(
    tool_name: &ToolName,
    arguments: &'a str,
) -> Result<Cow<'a, str>, FunctionCallError> {
    if tool_name.name.as_str() != LEGACY_SHELL_COMMAND_TOOL_NAME {
        return Ok(Cow::Borrowed(arguments));
    }

    let mut value: serde_json::Value = serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse shell_command arguments: {err}"))
    })?;
    let object = value.as_object_mut().ok_or_else(|| {
        FunctionCallError::RespondToModel(
            "failed to parse shell_command arguments: expected an object".to_string(),
        )
    })?;
    if !object.contains_key("cmd") {
        let command = object.remove("command").ok_or_else(|| {
            FunctionCallError::RespondToModel(
                "shell_command requires a command argument".to_string(),
            )
        })?;
        object.insert("cmd".to_string(), command);
    }
    // Legacy `shell_command` callers used `timeout_ms` and, later, `yield_time_ms`
    // to mean the initial wait. Translate either into `initial_wait_ms` (which
    // the current `exec_command` schema accepts) so old aliases keep working
    // instead of being rejected by the removed `yield_time_ms` field.
    if !object.contains_key("initial_wait_ms") {
        let legacy_wait = object
            .remove("timeout_ms")
            .or_else(|| object.remove("yield_time_ms"));
        if let Some(legacy_wait) = legacy_wait {
            object.insert("initial_wait_ms".to_string(), legacy_wait);
        }
    } else {
        object.remove("timeout_ms");
        object.remove("yield_time_ms");
    }

    serde_json::to_string(&value)
        .map(Cow::Owned)
        .map_err(|err| {
            FunctionCallError::RespondToModel(format!(
                "failed to normalize shell_command arguments: {err}"
            ))
        })
}

#[derive(Debug, Deserialize)]
struct ExecCommandEnvironmentArgs {
    #[serde(default)]
    environment_id: Option<String>,
    #[serde(default)]
    workdir: Option<String>,
}

fn effective_max_output_tokens(
    max_output_tokens: Option<usize>,
    truncation_policy: codex_utils_output_truncation::TruncationPolicy,
) -> usize {
    resolve_max_tokens(max_output_tokens).min(truncation_policy.token_budget())
}

fn output_notification_interval_from_args(
    interval_ms: Option<u64>,
) -> Result<std::time::Duration, FunctionCallError> {
    resolve_output_notification_interval_ms(interval_ms)
        .map(std::time::Duration::from_millis)
        .map_err(FunctionCallError::RespondToModel)
}

fn parse_arguments<T>(arguments: &str) -> Result<T, FunctionCallError>
where
    T: DeserializeOwned,
{
    serde_json::from_str(arguments).map_err(|err| {
        FunctionCallError::RespondToModel(format!("failed to parse function arguments: {err}"))
    })
}

fn parse_arguments_with_base_path<T>(
    arguments: &str,
    base_path: &codex_utils_absolute_path::AbsolutePathBuf,
) -> Result<T, FunctionCallError>
where
    T: DeserializeOwned,
{
    let _guard = codex_utils_absolute_path::AbsolutePathBufGuard::new(base_path);
    parse_arguments(arguments)
}

fn post_unified_exec_tool_use_payload(
    call_id: &str,
    payload: &tool_service_api::ToolPayload,
    result: &ExecCommandToolOutput,
) -> Option<PostToolUsePayload> {
    let command = result.hook_command.clone()?;
    let tool_use_id = if result.event_call_id.is_empty() {
        call_id.to_string()
    } else {
        result.event_call_id.clone()
    };
    let tool_response = result.post_tool_use_response(&tool_use_id, payload)?;
    Some(PostToolUsePayload {
        tool_name: HookToolName::bash(),
        tool_use_id,
        tool_input: serde_json::json!({ "command": command }),
        tool_response,
    })
}

fn exec_command_tool_output_from_run_output(output: ExecCommandRunOutput) -> ExecCommandToolOutput {
    ExecCommandToolOutput {
        event_call_id: output.event_call_id,
        chunk_id: output.chunk_id,
        wall_time: output.wall_time,
        raw_output: output.raw_output,
        max_output_tokens: output.max_output_tokens,
        process_id: output.process_id,
        exit_code: output.exit_code,
        original_token_count: output.original_token_count,
        hook_command: output.hook_command,
    }
}

fn terminal_size_for_exec_command(
    tty: bool,
    preferred_size: Option<thread_service_api::PreferredTerminalSize>,
) -> Option<ExecCommandTerminalSize> {
    if !tty {
        return None;
    }
    preferred_size.map(|size| ExecCommandTerminalSize {
        rows: size.rows,
        cols: size.cols,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use codex_approval_service_api::ApprovalServiceFuture;
    use command_service_api::CommandServiceFuture;
    use command_service_api::CommandSessionError;
    use command_service_api::CommandWaitOperation;
    use command_service_api::CommandWaitRequest;
    use command_service_api::RunningCommandSnapshot;
    use command_service_api::UserShellRunRequest;
    use command_service_api::WriteStdinOutput;
    use command_service_api::WriteStdinRequest;
    use permissions_service_api::PermissionsServiceFuture;
    use thread_service::test_support;
    use thread_service_api::TurnDiffTracker;

    struct PanickingApprovalService;

    impl ApprovalServiceApi for PanickingApprovalService {
        fn create_session_network_approval(
            &self,
        ) -> Arc<dyn codex_approval_service_api::SessionNetworkApprovalApi> {
            panic!("unexpected session network approval creation")
        }

        fn request_apply_patch_approval(
            &self,
            _request: codex_approval_service_api::ApplyPatchApprovalDispatch,
        ) -> ApprovalServiceFuture<'_, Result<(), String>> {
            Box::pin(async { panic!("unexpected apply_patch approval request") })
        }

        fn request_exec_command_approval(
            &self,
            _request: ExecCommandApprovalDispatch,
        ) -> ApprovalServiceFuture<'_, Result<ExecCommandApprovalOutcome, String>> {
            Box::pin(async { panic!("unexpected exec_command approval request") })
        }

        fn review_guardian_request(
            &self,
            _request: codex_approval_service_api::GuardianReviewDispatch,
        ) -> ApprovalServiceFuture<'_, codex_approval_service_api::GuardianReviewResult> {
            Box::pin(async { panic!("unexpected guardian review request") })
        }
    }

    struct PanickingCommandService;

    impl CommandServiceApi for PanickingCommandService {
        fn run_exec_command<'a>(
            &'a self,
            _session: Arc<dyn thread_service_api::ThreadContextCapability>,
            _approval_session: Arc<dyn codex_approval_service_api::ApprovalSessionCapability>,
            _state: Arc<dyn command_service_api::CommandServiceSessionState>,
            _turn: Arc<dyn ThreadRuntimeCapability>,
            _call_id: String,
            _display_item_id: String,
            _request: ExecCommandRunRequest,
        ) -> CommandServiceFuture<'a, Result<ExecCommandRunOutput, UnifiedExecError>> {
            Box::pin(async { panic!("unexpected exec_command run") })
        }

        fn begin_command_wait<'a>(
            &'a self,
            _state: Arc<dyn command_service_api::CommandServiceSessionState>,
            _request: CommandWaitRequest,
        ) -> CommandServiceFuture<'a, Result<Box<dyn CommandWaitOperation>, CommandSessionError>>
        {
            Box::pin(async { panic!("unexpected command_wait") })
        }

        fn write_command_stdin<'a>(
            &'a self,
            _state: Arc<dyn command_service_api::CommandServiceSessionState>,
            _request: WriteStdinRequest<'a>,
        ) -> CommandServiceFuture<'a, Result<WriteStdinOutput, CommandSessionError>> {
            Box::pin(async { panic!("unexpected command_write_stdin") })
        }

        fn run_user_shell_command<'a>(
            &'a self,
            _request: UserShellRunRequest,
        ) -> CommandServiceFuture<
            'a,
            protocol::error::Result<protocol::exec_output::ExecToolCallOutput>,
        > {
            Box::pin(async { panic!("unexpected user_shell run") })
        }
    }

    struct PanickingPermissionsService;

    impl PermissionsServiceApi for PanickingPermissionsService {
        fn create_exec_approval_requirement<'a>(
            &'a self,
            _exec_policy: &'a permissions_service_api::Policy,
            _request: ExecPolicyApprovalRequest<'a>,
        ) -> PermissionsServiceFuture<'a, command_service_api::ExecApprovalRequirement> {
            Box::pin(async { panic!("unexpected exec approval requirement request") })
        }
    }

    struct PanickingCommandState;

    impl command_service_api::CommandServiceSessionState for PanickingCommandState {
        fn allocate_process_id<'a>(&'a self) -> CommandServiceFuture<'a, i32> {
            Box::pin(async { panic!("unexpected allocate_process_id") })
        }

        fn release_process_id<'a>(&'a self, _process_id: i32) -> CommandServiceFuture<'a, ()> {
            Box::pin(async { panic!("unexpected release_process_id") })
        }

        fn has_running_process_for_thread<'a>(
            &'a self,
            _thread_id: protocol::ThreadId,
        ) -> CommandServiceFuture<'a, bool> {
            Box::pin(async { panic!("unexpected has_running_process_for_thread") })
        }

        fn running_processes_for_thread<'a>(
            &'a self,
            _thread_id: protocol::ThreadId,
        ) -> CommandServiceFuture<'a, Vec<RunningCommandSnapshot>> {
            Box::pin(async { panic!("unexpected running_processes_for_thread") })
        }

        fn terminate_all_processes<'a>(&'a self) -> CommandServiceFuture<'a, ()> {
            Box::pin(async { panic!("unexpected terminate_all_processes") })
        }

        fn run_exec_command<'a>(
            &'a self,
            _session: Arc<dyn thread_service_api::ThreadContextCapability>,
            _approval_session: Arc<dyn codex_approval_service_api::ApprovalSessionCapability>,
            _turn: Arc<dyn ThreadRuntimeCapability>,
            _call_id: String,
            _display_item_id: String,
            _request: ExecCommandRunRequest,
        ) -> CommandServiceFuture<'a, Result<ExecCommandRunOutput, UnifiedExecError>> {
            Box::pin(async { panic!("unexpected state.run_exec_command") })
        }

        fn begin_command_wait<'a>(
            &'a self,
            _request: CommandWaitRequest,
        ) -> CommandServiceFuture<'a, Result<Box<dyn CommandWaitOperation>, CommandSessionError>>
        {
            Box::pin(async { panic!("unexpected state.begin_command_wait") })
        }

        fn write_command_stdin<'a>(
            &'a self,
            _request: WriteStdinRequest<'a>,
        ) -> CommandServiceFuture<'a, Result<WriteStdinOutput, CommandSessionError>> {
            Box::pin(async { panic!("unexpected state.write_command_stdin") })
        }
    }

    #[tokio::test]
    async fn exec_command_rejects_incompatible_payload() {
        let (session, turn) = test_support::make_session_and_context().await;
        let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));

        let result = dispatch(
            Arc::new(PanickingApprovalService),
            Arc::new(PanickingCommandService),
            Arc::new(PanickingPermissionsService),
            session.clone(),
            session,
            Arc::new(PanickingCommandState),
            turn,
            tracker,
            "call-1".to_string(),
            ToolCall {
                call_id: "call-1".to_string(),
                tool_name: ToolName::plain("exec_command"),
                payload: tool_service_api::ToolPayload::Custom {
                    input: "{}".to_string(),
                },
            },
        )
        .await;

        let Err(FunctionCallError::Fatal(message)) = result else {
            panic!("expected incompatible payload error");
        };
        assert_eq!(
            message,
            "tool exec_command invoked with incompatible payload"
        );
    }

    #[test]
    fn legacy_shell_command_arguments_normalize_to_exec_command_shape() {
        let arguments = normalize_exec_command_arguments(
            &ToolName::plain(LEGACY_SHELL_COMMAND_TOOL_NAME),
            r#"{"command":"python3 -c 'print(42)'","workdir":"/tmp","timeout_ms":5000}"#,
        )
        .expect("legacy shell arguments should normalize");
        let arguments: serde_json::Value =
            serde_json::from_str(&arguments).expect("normalized arguments should be JSON");

        assert_eq!(arguments["cmd"], "python3 -c 'print(42)'");
        assert_eq!(arguments["workdir"], "/tmp");
        assert_eq!(arguments["initial_wait_ms"], 5000);
        assert!(arguments.get("yield_time_ms").is_none());
        assert!(arguments.get("command").is_none());
    }

    #[test]
    fn exec_command_rejects_removed_yield_time_ms_argument() {
        let parsed: Result<command_service_api::ExecCommandArgs, _> =
            serde_json::from_str(r#"{"cmd":"echo hi","yield_time_ms":5000}"#);
        let err = parsed.expect_err("yield_time_ms must be rejected as unsupported");
        assert!(
            err.to_string().contains("yield_time_ms"),
            "error should name the rejected field, got: {err}"
        );
    }

    #[test]
    fn legacy_shell_command_yield_time_ms_translates_to_initial_wait_ms() {
        let arguments = normalize_exec_command_arguments(
            &ToolName::plain(LEGACY_SHELL_COMMAND_TOOL_NAME),
            r#"{"command":"echo hi","yield_time_ms":4000}"#,
        )
        .expect("legacy shell arguments should normalize");
        let arguments: serde_json::Value =
            serde_json::from_str(&arguments).expect("normalized arguments should be JSON");
        assert_eq!(arguments["cmd"], "echo hi");
        assert_eq!(arguments["initial_wait_ms"], 4000);
        assert!(arguments.get("yield_time_ms").is_none());
    }

    #[test]
    fn terminal_size_is_only_forwarded_for_tty_exec_commands() {
        let preferred_size = thread_service_api::PreferredTerminalSize {
            rows: 37,
            cols: 118,
        };

        assert_eq!(
            terminal_size_for_exec_command(true, Some(preferred_size)),
            Some(ExecCommandTerminalSize {
                rows: 37,
                cols: 118,
            }),
        );
        assert_eq!(
            terminal_size_for_exec_command(false, Some(preferred_size)),
            None,
        );
        assert_eq!(terminal_size_for_exec_command(true, None), None);
    }

    #[test]
    fn output_notification_interval_from_args_defaults_and_accepts_custom_values() {
        assert_eq!(
            output_notification_interval_from_args(None).expect("default should resolve"),
            std::time::Duration::from_millis(
                command_service_api::DEFAULT_OUTPUT_NOTIFICATION_INTERVAL_MS
            )
        );
        assert_eq!(
            output_notification_interval_from_args(Some(2_000)).expect("custom should resolve"),
            std::time::Duration::from_millis(2_000)
        );
    }
}
