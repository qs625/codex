use std::sync::Arc;

use approval_service_api::ApprovalSessionCapability;
use tool_service_api::ToolSpecRequest;

pub(crate) struct TypedToolSpecRequest<'a> {
    pub(crate) config: &'a tool_config::ToolsConfig,
    pub(crate) session_capability: std::sync::Weak<dyn thread_service_api::ThreadContextCapability>,
    pub(crate) session: Arc<dyn thread_service_api::ThreadContextCapability>,
    pub(crate) approval_session: Arc<dyn ApprovalSessionCapability>,
    pub(crate) session_command_state: Arc<dyn command_service_api::CommandServiceSessionState>,
    pub(crate) session_command_interaction:
        Arc<dyn command_service_api::SessionCommandInteractionCaller>,
    pub(crate) turn: Arc<dyn thread_service_api::ThreadRuntimeCapability>,
    pub(crate) params: tool_service_api::ToolServiceParams<'a>,
}

impl<'a> TypedToolSpecRequest<'a> {
    pub(crate) fn from_request(request: ToolSpecRequest<'a>) -> TypedToolSpecRequest<'a> {
        TypedToolSpecRequest {
            config: request.config,
            session_capability: request.session_capability,
            session: request.session,
            approval_session: request.approval_session,
            session_command_state: request.session_command_state,
            session_command_interaction: request.session_command_interaction,
            turn: request.turn,
            params: request.params,
        }
    }
}
