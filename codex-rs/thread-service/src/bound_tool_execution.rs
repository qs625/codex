//! A tool's immutable authority and its scheduler-owned execution are distinct.
use std::sync::Arc;

use crate::session::turn_context::TurnContext;
use codex_sandboxing_api::{ResolvedApplyPatchEnvironment, ToolSandboxContext};
use codex_utils_absolute_path::AbsolutePathBuf;
use codex_utils_output_truncation::TruncationPolicy;
use protocol::config_types::{ApprovalsReviewer, ModeKind, WindowsSandboxLevel};
use protocol::models::{PermissionProfile, AdditionalPermissionProfile};
use protocol::permissions::FileSystemSandboxPolicy;
use protocol::protocol::{AskForApproval, EventMsg};
use thread_service_api::*;
use tool_service_api::{FunctionCallError, ToolName};

#[derive(Clone)]
pub(crate) struct BoundTurnCapabilities {
    pub(crate) authority: Arc<TurnContext>,
    pub(crate) owner: Arc<TurnContext>,
    cancellation: tokio_util::sync::CancellationToken,
}

impl From<Arc<TurnContext>> for BoundTurnCapabilities {
    fn from(turn: Arc<TurnContext>) -> Self {
        Self {
            authority: Arc::clone(&turn), owner: turn,
            cancellation: tokio_util::sync::CancellationToken::new(),
        }
    }
}

impl BoundTurnCapabilities {
    pub(crate) fn new(
        authority: Arc<TurnContext>, owner: Arc<TurnContext>,
        cancellation: tokio_util::sync::CancellationToken,
    ) -> Arc<Self> {
        Arc::new(Self { authority, owner, cancellation })
    }
}

/// Only wraps response-channel waits, before any external effect is issued.
/// Cancelling one of these waits closes its receiver; pruning closed senders
/// cannot withdraw another invocation's live callback.
#[expect(clippy::await_holding_invalid_type, reason = "active_turn is held while pruning the bound tool's closed callbacks so the task cannot be torn down mid-callback")]
pub(crate) async fn await_callback<T>(
    turn: &dyn ThreadTurnCapability,
    future: impl std::future::Future<Output = T>,
) -> Option<T> {
    let Some(bound) = turn.as_any().downcast_ref::<BoundTurnCapabilities>() else {
        return Some(future.await);
    };
    let result = {
        let mut future = Box::pin(future);
        tokio::select! {
            biased;
            _ = bound.cancellation.cancelled() => None,
            result = &mut future => Some(result),
        }
    };
    if result.is_none()
        && let Some(session) = bound.owner.session.upgrade()
    {
        let active = session.active_turn.lock().await;
        if let Some(active) = active.as_ref()
            && active.tasks.contains_key(&bound.owner.sub_id)
        {
            active.turn_state.lock().await.prune_closed_tool_callbacks();
        }
    }
    result
}

// Delegation is deliberately local: no provider-facing capability or durable
// lease is added. Policy getters always use the original immutable context.
macro_rules! authority {
    ($cap:ident; $(fn $name:ident(&self $(, $arg:ident: $ty:ty)*) -> $ret:ty;)*) => {$(
        fn $name(&self $(, $arg: $ty)*) -> $ret {
            $cap::$name(self.authority.as_ref() $(, $arg)*)
        }
    )*};
}

impl ThreadCapability for BoundTurnCapabilities {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) { self }
}

impl ThreadTurnCapability for BoundTurnCapabilities {
    fn as_any(&self) -> &(dyn std::any::Any + Send + Sync) { self }
    fn into_any_arc(self: Arc<Self>) -> Arc<dyn std::any::Any + Send + Sync> { self }
    fn rollout_turn_id(&self) -> String { self.owner.sub_id.clone() }
    fn runtime_turn_id_str(&self) -> &str { &self.owner.sub_id }
    authority! { ThreadTurnCapability;
        fn tool_dispatch_telemetry(&self) -> session_telemetry_api::SharedSessionTelemetry;
        fn base_tool_result_tags(&self) -> ToolTelemetryTags;
        fn discovery_context(&self) -> ThreadDiscoveryContext;
        fn approval_policy(&self) -> AskForApproval;
        fn approvals_reviewer(&self) -> ApprovalsReviewer;
        fn permission_profile(&self) -> PermissionProfile;
        fn file_system_sandbox_policy(&self) -> FileSystemSandboxPolicy;
        fn windows_sandbox_level(&self) -> WindowsSandboxLevel;
        fn tool_sandbox_context(&self) -> ToolSandboxContext;
        fn resolve_apply_patch_environment(&self, environment_id: Option<&str>) -> Result<Option<ResolvedApplyPatchEnvironment>, FunctionCallError>;
        fn thread_id(&self) -> protocol::ThreadId;
        fn truncation_policy(&self) -> TruncationPolicy;
        fn apply_patch_streaming_events_enabled(&self) -> bool;
        fn collaboration_mode_kind(&self) -> ModeKind;
        fn legacy_cwd(&self) -> AbsolutePathBuf;
        fn is_non_root_agent(&self) -> bool;
        fn supports_image_input(&self) -> bool;
        fn app_server_client_name(&self) -> Option<&str>;
        fn auth_elicitation_enabled(&self) -> bool;
        fn tool_call_mcp_elicitation_enabled(&self) -> bool;
        fn mcp_turn_metadata(&self) -> Option<serde_json::Value>;
        fn mcp_sandbox_state(&self) -> mcp_types::SandboxState;
        fn refresh_accessible_connectors_cache_from_mcp_tools(&self, auth: Option<&mcp_types::CodexAppsAuthContext>, tools: &[mcp_types::ToolInfo]) -> ();
        fn codex_app_tool_policy(&self, metadata: Option<&mcp_types::McpToolApprovalMetadata>, tool_name: &str) -> ThreadAppToolPolicy;
    }
    fn auth_snapshot<'a>(&'a self) -> SessionCapabilityFuture<'a, Option<codex_auth_types::RequestAuthSnapshot>> {
        ThreadTurnCapability::auth_snapshot(self.authority.as_ref())
    }
    fn cached_accessible_connectors_from_mcp_tools<'a>(&'a self, auth: Option<&'a codex_auth_types::RequestAuthSnapshot>) -> SessionCapabilityFuture<'a, Option<Vec<codex_connectors_api::AppInfo>>> {
        ThreadTurnCapability::cached_accessible_connectors_from_mcp_tools(self.authority.as_ref(), auth)
    }
    fn session_collaboration_mode<'a>(&'a self) -> SessionCapabilityFuture<'a, ModeKind> {
        ThreadTurnCapability::session_collaboration_mode(self.authority.as_ref())
    }
    fn emit_event<'a>(&'a self, event: EventMsg) -> SessionCapabilityFuture<'a, ()> {
        ThreadTurnCapability::emit_event(self.owner.as_ref(), event)
    }
    fn request_permissions<'a>(&'a self, call_id: String, args: protocol::request_permissions::RequestPermissionsArgs, cancel: tokio_util::sync::CancellationToken) -> SessionCapabilityFuture<'a, Option<protocol::request_permissions::RequestPermissionsResponse>> {
        Box::pin(async move {
            if !crate::session_capability::approval_origin_active(self).await {
                return Some(protocol::request_permissions::RequestPermissionsResponse {
                    permissions: Default::default(),
                    scope: protocol::request_permissions::PermissionGrantScope::Turn,
                    strict_auto_review: false,
                });
            }
            // A live authority is the actual original task; no new owner's
            // broader policy can reach hooks or guardian.
            ThreadTurnCapability::request_permissions(self.authority.as_ref(), call_id, args, cancel).await
        })
    }
    fn request_user_input<'a>(&'a self, call_id: String, args: protocol::request_user_input::RequestUserInputArgs) -> SessionCapabilityFuture<'a, Option<protocol::request_user_input::RequestUserInputResponse>> {
        Box::pin(async move {
            await_callback(self, ThreadTurnCapability::request_user_input(self.owner.as_ref(), call_id, args))
                .await.flatten()
        })
    }
    fn request_dynamic_tool<'a>(&'a self, call_id: String, name: ToolName, arguments: serde_json::Value) -> SessionCapabilityFuture<'a, Option<protocol::dynamic_tools::DynamicToolResponse>> {
        // This sends an execution request to an external client. Once issued,
        // cancellation is not evidence that its effect stopped: the scheduler
        // retains this future until the real response arrives. A restart
        // prepare that cannot join it must time out and block the switch.
        ThreadTurnCapability::request_dynamic_tool(self.owner.as_ref(), call_id, name, arguments)
    }
}

impl ThreadRuntimeCapability for BoundTurnCapabilities {
    fn runtime_turn_id(&self) -> String { self.owner.sub_id.clone() }
    authority! { ThreadRuntimeCapability;
        fn can_request_original_image_detail(&self) -> bool;
        fn resolve_environment(&self, id: Option<&str>) -> Result<Option<ResolvedApplyPatchEnvironment>, FunctionCallError>;
        fn file_system_sandbox_context(&self, additional: Option<AdditionalPermissionProfile>, cwd: &AbsolutePathBuf) -> codex_file_system::FileSystemSandboxContext;
        fn routes_approval_to_guardian(&self) -> bool;
        fn current_exec_policy(&self) -> Arc<permissions_service_api::Policy>;
        fn shell_environment_policy(&self) -> protocol::config_types::ShellEnvironmentPolicy;
        fn runtime_shell(&self) -> RuntimeShell;
        fn tool_user_shell_type(&self) -> tool_config::ToolUserShellType;
        fn exec_permission_approvals_enabled(&self) -> bool;
        fn request_permissions_tool_enabled(&self) -> bool;
        fn resolve_model_shell(&self, path: &std::path::Path) -> RuntimeShell;
        fn resolve_exec_command(&self, command: &str, login: Option<bool>, shell: Option<&RuntimeShell>) -> Result<ResolvedExecCommand, String>;
        fn preferred_terminal_size(&self) -> Option<PreferredTerminalSize>;
        fn shell_env_overrides(&self) -> std::collections::HashMap<String, String>;
        fn resolve_shell_workdir(&self, workdir: Option<String>) -> AbsolutePathBuf;
        fn resolve_turn_path(&self, path: Option<String>) -> AbsolutePathBuf;
        fn unified_exec_shell_mode(&self) -> tool_config::UnifiedExecShellMode;
        fn allow_login_shell(&self) -> bool;
        fn active_network(&self) -> Option<codex_network_proxy_api::SharedNetworkProxyRuntime>;
        fn emit_unified_exec_tty_metric(&self, tty: bool) -> ();
        fn resolve_exec_command_environment(&self, id: Option<&str>, workdir: Option<&str>) -> Result<Option<codex_sandboxing_api::ResolvedExecCommandEnvironment>, FunctionCallError>;
    }
    fn maybe_emit_implicit_skill_invocation<'a>(&'a self, command: &'a str, workdir: &'a AbsolutePathBuf) -> SessionCapabilityFuture<'a, ()> {
        Box::pin(async move {
            crate::skills::maybe_emit_bound_implicit_skill_invocation(
                &self.owner.session_arc(), self.authority.as_ref(), self.owner.as_ref(), command, workdir,
            ).await;
        })
    }
    fn begin_tool_network_approval<'a>(&'a self, spec: Option<NetworkApprovalSpec<ToolRuntimeNetworkApprovalTrigger>>) -> SessionCapabilityFuture<'a, Option<Arc<dyn ToolRuntimeNetworkApprovalHandle>>> {
        // Registration retains the origin id. The network permission owner
        // resolves that exact active task only when a NEW grant is required.
        self.authority.begin_tool_network_approval(spec)
    }
}
