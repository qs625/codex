use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Weak;

use arg0::Arg0DispatchPaths;
use exec_server::EnvironmentManager;
use extension_api::empty_extension_registry;
use login::AuthManager;
use login::default_client::USER_AGENT_SUFFIX;
use login::default_client::get_codex_user_agent;
use login::model_provider_auth_manager;
use terminal_detection::user_agent;
use protocol::ThreadId;
use protocol::protocol::SessionSource;
use protocol::protocol::Submission;
use rmcp::model::CallToolRequestParams;
use rmcp::model::CallToolResult;
use rmcp::model::ClientNotification;
use rmcp::model::ClientRequest;
use rmcp::model::ErrorCode;
use rmcp::model::ErrorData;
use rmcp::model::Implementation;
use rmcp::model::InitializeResult;
use rmcp::model::JsonRpcError;
use rmcp::model::JsonRpcNotification;
use rmcp::model::JsonRpcRequest;
use rmcp::model::JsonRpcResponse;
use rmcp::model::RequestId;
use rmcp::model::ServerCapabilities;
use rmcp::model::ToolsCapability;
use rollout::StateDbHandle;
use serde_json::json;
use thread_service::ThreadAuthRuntimes;
use thread_service::ThreadService;
use thread_service::config::Config;
use thread_service::config::ThreadStoreConfig;
use tokio::sync::Mutex;
use tokio::task;

use crate::outgoing_message::OutgoingMessageSender;
use crate::tool_config::ToolCallParam;
use crate::tool_config::ToolCallReplyParam;
use crate::tool_config::create_tool_for_codex_tool_call_param;
use crate::tool_config::create_tool_for_codex_tool_call_reply_param;

fn thread_store_from_config(
    config: &Config,
    state_db: Option<StateDbHandle>,
) -> Arc<dyn thread_store::ThreadStore> {
    match &config.experimental_thread_store {
        ThreadStoreConfig::Local => Arc::new(thread_store::LocalThreadStore::new(
            thread_store::LocalThreadStoreConfig::from_config(config),
            state_db,
        )),
        ThreadStoreConfig::InMemory { id } => thread_store::InMemoryThreadStore::for_id(id),
    }
}

pub(crate) struct MessageProcessor {
    outgoing: Arc<OutgoingMessageSender>,
    initialized: bool,
    arg0_paths: Arg0DispatchPaths,
    thread_service: Arc<ThreadService>,
    running_requests_id_to_codex_uuid: Arc<Mutex<HashMap<RequestId, ThreadId>>>,
}

impl MessageProcessor {
    /// Create a new `MessageProcessor`, retaining a handle to the outgoing
    /// `Sender` so handlers can enqueue messages to be written to stdout.
    pub(crate) async fn new(
        outgoing: OutgoingMessageSender,
        arg0_paths: Arg0DispatchPaths,
        config: Arc<Config>,
        environment_manager: Arc<EnvironmentManager>,
        state_db: Option<StateDbHandle>,
        installation_id: String,
    ) -> Self {
        let outgoing = Arc::new(outgoing);
        let auth_manager = AuthManager::shared_from_config(
            config.as_ref(),
            /*enable_codex_api_key_env*/ false,
        )
        .await;
        let auth_runtimes = ThreadAuthRuntimes::from_auth_runtime(
            auth_manager.clone(),
            model_provider_auth_manager(Some(auth_manager)),
        );
        let thread_service = Arc::new_cyclic(|thread_service: &Weak<ThreadService>| {
            let agent_tool_runtime: Weak<dyn tool_service::AgentToolRuntime> =
                thread_service.clone();
            let approval_service = Arc::new(approval_service::ApprovalService);
            let mcp_service = Arc::new(mcp_service::McpService::new(approval_service.clone()));
            let command_service = Arc::new(command_service::CommandService::new());
            let tool_service = Arc::new(tool_service::ToolService::new(
                approval_service,
                command_service.clone(),
                Arc::new(goal_service::GoalService),
                mcp_service.clone(),
                Arc::new(permissions_service::PermissionsService),
                agent_tool_runtime,
            ));
            ThreadService::new_with_openai_file_uploader(
                config.as_ref(),
                auth_runtimes,
                SessionSource::Mcp,
                environment_manager,
                empty_extension_registry(),
                /*analytics_events_client*/ None,
                thread_store_from_config(config.as_ref(), state_db.clone()),
                state_db,
                Arc::new(thread_store::DefaultLiveThreadFactory),
                installation_id,
                /*attestation_provider*/ None,
                Arc::new(model_service::DefaultModelProviderFactory),
                Arc::new(code_mode::V8CodeModeRuntimeFactory),
                command_service,
                Arc::new(approval_service::ApprovalService),
                Arc::new(goal_service::GoalService),
                Arc::new(mcp_service::DefaultMcpAuthRuntime),
                Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
                Arc::new(openai_files::ReqwestOpenAiFileUploader),
                Arc::new(permissions_service::StarlarkExecPolicyLoader),
                Arc::new(model_service::DefaultApiRuntimeFactory::default()),
                Arc::new(network_proxy::DefaultNetworkProxyRuntimeFactory),
                Arc::new(sandboxing::SandboxManager::new()),
                Arc::new(otel::OtelSessionTelemetryFactory),
                Arc::new(hooks::HooksRuntimeFactory),
                Arc::new(memory_service::FsMemoryToolDeveloperInstructionsProvider),
                Arc::new(skill_service::SkillService::new_with_restriction_product(
                    config.codex_home.clone(),
                    config.bundled_skills_enabled(),
                    SessionSource::Mcp.restriction_product(),
                )),
                tool_service,
                mcp_service,
            )
            .with_terminal_type(user_agent())
        });
        Self {
            outgoing,
            initialized: false,
            arg0_paths,
            thread_service,
            running_requests_id_to_codex_uuid: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn process_request(&mut self, request: JsonRpcRequest<ClientRequest>) {
        let request_id = request.id.clone();
        let client_request = request.request;

        match client_request {
            ClientRequest::InitializeRequest(params) => {
                self.handle_initialize(request_id, params.params).await;
            }
            ClientRequest::PingRequest(_params) => {
                self.handle_ping(request_id).await;
            }
            ClientRequest::ListResourcesRequest(params) => {
                tracing::info!("resources/list -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "resources/list")
                    .await;
            }
            ClientRequest::ListResourceTemplatesRequest(params) => {
                tracing::info!("resources/templates/list -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "resources/templates/list")
                    .await;
            }
            ClientRequest::ReadResourceRequest(params) => {
                tracing::info!("resources/read -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "resources/read")
                    .await;
            }
            ClientRequest::SubscribeRequest(params) => {
                tracing::info!("resources/subscribe -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "resources/subscribe")
                    .await;
            }
            ClientRequest::UnsubscribeRequest(params) => {
                tracing::info!("resources/unsubscribe -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "resources/unsubscribe")
                    .await;
            }
            ClientRequest::ListPromptsRequest(params) => {
                tracing::info!("prompts/list -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "prompts/list")
                    .await;
            }
            ClientRequest::GetPromptRequest(params) => {
                tracing::info!("prompts/get -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "prompts/get")
                    .await;
            }
            ClientRequest::ListToolsRequest(params) => {
                self.handle_list_tools(request_id, params.params).await;
            }
            ClientRequest::CallToolRequest(params) => {
                self.handle_call_tool(request_id, params.params).await;
            }
            ClientRequest::SetLevelRequest(params) => {
                tracing::info!("logging/setLevel -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "logging/setLevel")
                    .await;
            }
            ClientRequest::CompleteRequest(params) => {
                tracing::info!("completion/complete -> params: {:?}", params.params);
                self.handle_unsupported_request(request_id, "completion/complete")
                    .await;
            }
            ClientRequest::GetTaskInfoRequest(_) => {
                self.handle_unsupported_request(request_id, "tasks/get_info")
                    .await;
            }
            ClientRequest::ListTasksRequest(_) => {
                self.handle_unsupported_request(request_id, "tasks/list")
                    .await;
            }
            ClientRequest::GetTaskResultRequest(_) => {
                self.handle_unsupported_request(request_id, "tasks/get_result")
                    .await;
            }
            ClientRequest::CancelTaskRequest(_) => {
                self.handle_unsupported_request(request_id, "tasks/cancel")
                    .await;
            }
            ClientRequest::CustomRequest(custom) => {
                self.handle_unsupported_request(request_id, &custom.method)
                    .await;
            }
        }
    }

    pub(crate) async fn process_response(&mut self, response: JsonRpcResponse<serde_json::Value>) {
        tracing::info!("<- response: {:?}", response);
        let JsonRpcResponse { id, result, .. } = response;
        self.outgoing.notify_client_response(id, result).await
    }

    pub(crate) async fn process_notification(
        &mut self,
        notification: JsonRpcNotification<ClientNotification>,
    ) {
        match notification.notification {
            ClientNotification::CancelledNotification(params) => {
                self.handle_cancelled_notification(params.params).await;
            }
            ClientNotification::ProgressNotification(params) => {
                self.handle_progress_notification(params.params);
            }
            ClientNotification::RootsListChangedNotification(_params) => {
                self.handle_roots_list_changed();
            }
            ClientNotification::InitializedNotification(_) => {
                self.handle_initialized_notification();
            }
            ClientNotification::CustomNotification(_) => {
                tracing::warn!("ignoring custom client notification");
            }
        }
    }

    pub(crate) async fn process_error(&mut self, err: JsonRpcError) {
        tracing::error!("<- error: {:?}", err);
        // A JSON-RPC error response for a server-initiated request (for
        // example an approval/elicitation the client rejected) must release
        // its waiting callback; otherwise the approval task stays pending
        // until the generic timeout. The id space is the server request id
        // returned by `send_request`.
        self.outgoing.cancel_pending_request(err.id).await;
    }

    async fn handle_initialize(
        &mut self,
        id: RequestId,
        params: rmcp::model::InitializeRequestParams,
    ) {
        tracing::info!("initialize -> params: {:?}", params);

        if self.initialized {
            self.outgoing
                .send_error(
                    id,
                    ErrorData::invalid_request("initialize called more than once", None),
                )
                .await;
            return;
        }

        let client_info = params.client_info;
        let name = client_info.name;
        let version = client_info.version;
        let user_agent_suffix = format!("{name}; {version}");
        *USER_AGENT_SUFFIX
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(user_agent_suffix);

        let server_info = Implementation {
            name: "morpheus-mcp-server".to_string(),
            title: Some("Morpheus".to_string()),
            version: env!("CARGO_PKG_VERSION").to_string(),
            description: None,
            icons: None,
            website_url: None,
        };

        // Preserve Codex's existing non-spec `serverInfo.user_agent` field.
        let mut server_info_value = match serde_json::to_value(&server_info) {
            Ok(value) => value,
            Err(err) => {
                self.outgoing
                    .send_error(
                        id,
                        ErrorData::internal_error(
                            format!("failed to serialize server info: {err}"),
                            None,
                        ),
                    )
                    .await;
                return;
            }
        };
        if let serde_json::Value::Object(ref mut obj) = server_info_value {
            obj.insert("user_agent".to_string(), json!(get_codex_user_agent()));
        }

        let mut result_value = match serde_json::to_value(InitializeResult {
            capabilities: ServerCapabilities {
                tools: Some(ToolsCapability {
                    list_changed: Some(true),
                }),
                ..Default::default()
            },
            instructions: None,
            protocol_version: params.protocol_version,
            server_info,
        }) {
            Ok(value) => value,
            Err(err) => {
                self.outgoing
                    .send_error(
                        id,
                        ErrorData::internal_error(
                            format!("failed to serialize initialize response: {err}"),
                            None,
                        ),
                    )
                    .await;
                return;
            }
        };

        if let serde_json::Value::Object(ref mut obj) = result_value {
            obj.insert("serverInfo".to_string(), server_info_value);
        }

        self.initialized = true;
        self.outgoing.send_response(id, result_value).await;
    }

    async fn handle_ping(&self, id: RequestId) {
        tracing::info!("ping");
        self.outgoing.send_response(id, json!({})).await;
    }

    async fn handle_list_tools(
        &self,
        id: RequestId,
        params: Option<rmcp::model::PaginatedRequestParams>,
    ) {
        tracing::trace!("tools/list -> {params:?}");
        let result = rmcp::model::ListToolsResult {
            meta: None,
            tools: vec![
                create_tool_for_codex_tool_call_param(),
                create_tool_for_codex_tool_call_reply_param(),
            ],
            next_cursor: None,
        };

        self.outgoing.send_response(id, result).await;
    }

    async fn handle_call_tool(&self, id: RequestId, params: CallToolRequestParams) {
        tracing::info!("tools/call -> params: {:?}", params);
        let CallToolRequestParams {
            name, arguments, ..
        } = params;

        match name.as_ref() {
            "codex" => self.handle_tool_call_codex(id, arguments).await,
            "codex-reply" => {
                self.handle_tool_call_codex_session_reply(id, arguments)
                    .await
            }
            _ => {
                let result = CallToolResult::error(vec![rmcp::model::Content::text(format!(
                    "Unknown tool '{name}'"
                ))]);
                self.outgoing.send_response(id, result).await;
            }
        }
    }

    async fn handle_tool_call_codex(
        &self,
        id: RequestId,
        arguments: Option<rmcp::model::JsonObject>,
    ) {
        let arguments = arguments.map(serde_json::Value::Object);
        let (initial_prompt, config): (String, Config) = match arguments {
            Some(json_val) => match serde_json::from_value::<ToolCallParam>(json_val) {
                Ok(tool_cfg) => match tool_cfg.into_config(self.arg0_paths.clone()).await {
                    Ok(cfg) => cfg,
                    Err(e) => {
                        let result = CallToolResult::error(vec![rmcp::model::Content::text(
                            format!("Failed to load Codex configuration from overrides: {e}"),
                        )]);
                        self.outgoing.send_response(id, result).await;
                        return;
                    }
                },
                Err(e) => {
                    let result = CallToolResult::error(vec![rmcp::model::Content::text(format!(
                        "Failed to parse configuration for Codex tool: {e}"
                    ))]);
                    self.outgoing.send_response(id, result).await;
                    return;
                }
            },
            None => {
                let result = CallToolResult::error(vec![rmcp::model::Content::text(
                    "Missing arguments for codex tool-call; the `prompt` field is required.",
                )]);
                self.outgoing.send_response(id, result).await;
                return;
            }
        };

        // Clone outgoing and server to move into async task.
        let outgoing = self.outgoing.clone();
        let thread_service = self.thread_service.clone();
        let running_requests_id_to_codex_uuid = self.running_requests_id_to_codex_uuid.clone();

        // Spawn an async task to handle the Codex session so that we do not
        // block the synchronous message-processing loop.
        task::spawn(async move {
            // Run the Codex session and stream events back to the client.
            crate::codex_tool_runner::run_codex_tool_session(
                id,
                initial_prompt,
                config,
                outgoing,
                thread_service,
                running_requests_id_to_codex_uuid,
            )
            .await;
        });
    }

    async fn handle_tool_call_codex_session_reply(
        &self,
        request_id: RequestId,
        arguments: Option<rmcp::model::JsonObject>,
    ) {
        let arguments = arguments.map(serde_json::Value::Object);

        // parse arguments
        let codex_tool_call_reply_param: ToolCallReplyParam = match arguments {
            Some(json_val) => match serde_json::from_value::<ToolCallReplyParam>(json_val) {
                Ok(params) => params,
                Err(e) => {
                    tracing::error!("Failed to parse Codex tool call reply parameters: {e}");
                    let result = CallToolResult::error(vec![rmcp::model::Content::text(format!(
                        "Failed to parse configuration for Codex tool: {e}"
                    ))]);
                    self.outgoing.send_response(request_id, result).await;
                    return;
                }
            },
            None => {
                tracing::error!(
                    "Missing arguments for codex-reply tool-call; the `thread_id` and `prompt` fields are required."
                );
                let result = CallToolResult::error(vec![rmcp::model::Content::text(
                    "Missing arguments for codex-reply tool-call; the `thread_id` and `prompt` fields are required.",
                )]);
                self.outgoing.send_response(request_id, result).await;
                return;
            }
        };

        let thread_id = match codex_tool_call_reply_param.get_thread_id() {
            Ok(id) => id,
            Err(e) => {
                tracing::error!("Failed to parse thread_id: {e}");
                let result = CallToolResult::error(vec![rmcp::model::Content::text(format!(
                    "Failed to parse thread_id: {e}"
                ))]);
                self.outgoing.send_response(request_id, result).await;
                return;
            }
        };

        // Clone outgoing to move into async task.
        let outgoing = self.outgoing.clone();
        let running_requests_id_to_codex_uuid = self.running_requests_id_to_codex_uuid.clone();

        let codex = match self.thread_service.get_thread(thread_id).await {
            Ok(c) => c,
            Err(_) => {
                tracing::warn!("Session not found for thread_id: {thread_id}");
                let result = crate::codex_tool_runner::create_call_tool_result_with_thread_id(
                    thread_id,
                    format!("Session not found for thread_id: {thread_id}"),
                    Some(true),
                );
                outgoing.send_response(request_id, result).await;
                return;
            }
        };

        // Spawn the long-running reply handler.
        let prompt = codex_tool_call_reply_param.prompt;
        tokio::spawn({
            async move {
                crate::codex_tool_runner::run_codex_tool_session_reply(
                    thread_id,
                    codex,
                    outgoing,
                    request_id,
                    prompt,
                    running_requests_id_to_codex_uuid,
                )
                .await;
            }
        });
    }

    async fn handle_unsupported_request(&self, id: RequestId, method: &str) {
        self.outgoing
            .send_error(
                id,
                ErrorData::new(
                    ErrorCode::METHOD_NOT_FOUND,
                    format!("method not found: {method}"),
                    Some(json!({ "method": method })),
                ),
            )
            .await;
    }

    // ---------------------------------------------------------------------
    // Notification handlers
    // ---------------------------------------------------------------------

    async fn handle_cancelled_notification(&self, params: rmcp::model::CancelledNotificationParam) {
        let request_id = params.request_id;
        // Create a stable string form early for logging and submission id.
        let request_id_string = request_id.to_string();

        // Atomically claim and unregister the request before awaiting thread
        // lookup or interrupt submission. This mirrors the runner's terminal
        // cleanup and prevents a delayed cancellation from removing a later
        // request that reuses the same JSON-RPC id.
        let thread_id = {
            let mut map_guard = self.running_requests_id_to_codex_uuid.lock().await;
            match map_guard.remove(&request_id) {
                Some(id) => id,
                None => {
                    tracing::warn!("Session not found for request_id: {request_id_string}");
                    return;
                }
            }
        };
        tracing::info!("thread_id: {thread_id}");

        // Obtain the Codex thread from the server.
        let codex_arc = match self.thread_service.get_thread(thread_id).await {
            Ok(c) => c,
            Err(_) => {
                tracing::warn!("Session not found for thread_id: {thread_id}");
                return;
            }
        };

        // Submit interrupt to Codex.
        if let Err(e) = codex_arc
            .submit_with_id(Submission {
                id: request_id_string,
                op: protocol::protocol::Op::Interrupt,
                trace: None,
            })
            .await
        {
            tracing::error!("Failed to submit interrupt to Codex: {e}");
            return;
        }
    }

    fn handle_progress_notification(&self, params: rmcp::model::ProgressNotificationParam) {
        tracing::info!("notifications/progress -> params: {:?}", params);
    }

    fn handle_roots_list_changed(&self) {
        tracing::info!("notifications/roots/list_changed");
    }

    fn handle_initialized_notification(&self) {
        tracing::info!("notifications/initialized");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::outgoing_message::OutgoingError;
    use crate::outgoing_message::OutgoingMessage;
    use crate::outgoing_message::OutgoingResponse;
    use core_test_support::load_default_config_for_test;
    use pretty_assertions::assert_eq;
    use rmcp::model::ClientCapabilities;
    use rmcp::model::InitializeRequestParams;
    use rmcp::model::JsonRpcVersion2_0;
    use rmcp::model::ProtocolVersion;
    use tempfile::TempDir;
    use tokio::sync::mpsc;

    async fn test_processor(
        codex_home: &TempDir,
    ) -> (MessageProcessor, mpsc::UnboundedReceiver<OutgoingMessage>) {
        let config = load_default_config_for_test(codex_home).await;
        let (outgoing_tx, outgoing_rx) = mpsc::unbounded_channel();
        let processor = MessageProcessor::new(
            OutgoingMessageSender::new(outgoing_tx),
            Arg0DispatchPaths::default(),
            Arc::new(config),
            Arc::new(EnvironmentManager::default_for_tests()),
            /*state_db*/ None,
            "test-installation-id".to_string(),
        )
        .await;
        (processor, outgoing_rx)
    }

    fn initialize_request(id: RequestId) -> JsonRpcRequest<ClientRequest> {
        JsonRpcRequest {
            jsonrpc: JsonRpcVersion2_0,
            id,
            request: ClientRequest::InitializeRequest(rmcp::model::InitializeRequest {
                method: Default::default(),
                params: InitializeRequestParams {
                    meta: None,
                    protocol_version: ProtocolVersion::V_2025_03_26,
                    capabilities: ClientCapabilities::default(),
                    client_info: Implementation {
                        name: "test-client".to_string(),
                        title: None,
                        version: "0.0.0".to_string(),
                        description: None,
                        icons: None,
                        website_url: None,
                    },
                },
                extensions: Default::default(),
            }),
        }
    }

    #[tokio::test]
    async fn resources_list_request_returns_method_not_found() {
        let codex_home = TempDir::new().expect("temp dir");
        let (mut processor, mut outgoing_rx) = test_processor(&codex_home).await;
        let request_id = RequestId::Number(1);

        processor
            .process_request(JsonRpcRequest {
                jsonrpc: JsonRpcVersion2_0,
                id: request_id.clone(),
                request: ClientRequest::ListResourcesRequest(
                    rmcp::model::ListResourcesRequest {
                        method: Default::default(),
                        params: None,
                        extensions: Default::default(),
                    },
                ),
            })
            .await;

        let message = outgoing_rx.recv().await.expect("outgoing message");
        let OutgoingMessage::Error(OutgoingError { id, error }) = message else {
            panic!("expected error response");
        };
        assert_eq!(id, request_id);
        assert_eq!(error.code, ErrorCode::METHOD_NOT_FOUND);
        assert_eq!(error.message.as_ref(), "method not found: resources/list");
        assert_eq!(error.data, Some(json!({ "method": "resources/list" })));
    }

    #[tokio::test]
    async fn prompts_list_request_returns_method_not_found() {
        let codex_home = TempDir::new().expect("temp dir");
        let (mut processor, mut outgoing_rx) = test_processor(&codex_home).await;
        let request_id = RequestId::Number(2);

        processor
            .process_request(JsonRpcRequest {
                jsonrpc: JsonRpcVersion2_0,
                id: request_id.clone(),
                request: ClientRequest::ListPromptsRequest(rmcp::model::ListPromptsRequest {
                    method: Default::default(),
                    params: None,
                    extensions: Default::default(),
                }),
            })
            .await;

        let message = outgoing_rx.recv().await.expect("outgoing message");
        let OutgoingMessage::Error(OutgoingError { id, error }) = message else {
            panic!("expected error response");
        };
        assert_eq!(id, request_id);
        assert_eq!(error.code, ErrorCode::METHOD_NOT_FOUND);
        assert_eq!(error.message.as_ref(), "method not found: prompts/list");
        assert_eq!(error.data, Some(json!({ "method": "prompts/list" })));
    }

    #[tokio::test]
    async fn initialize_capabilities_only_advertise_tools() {
        let codex_home = TempDir::new().expect("temp dir");
        let (mut processor, mut outgoing_rx) = test_processor(&codex_home).await;
        let request_id = RequestId::Number(3);

        processor
            .process_request(initialize_request(request_id.clone()))
            .await;

        let message = outgoing_rx.recv().await.expect("outgoing message");
        let OutgoingMessage::Response(OutgoingResponse { id, result }) = message else {
            panic!("expected initialize response");
        };
        assert_eq!(id, request_id);
        assert_eq!(
            result["capabilities"],
            json!({
                "tools": {
                    "listChanged": true
                }
            })
        );
    }
}
