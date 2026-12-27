// Regression coverage for T68-44 (5ce55e248d): MCP tool dispatch must build the
// PostToolUse payload from the resolved MCP tool identity, the tool input and
// the MCP result, and MCP resource helpers must not emit PostToolUse at all.
//
// These run inside the `thread-service` lib target, which is the CI job that
// executes the real `tool-service` dispatch against a session fixture.
mod mcp_post_tool_use_tests {
    use super::*;
    use config_types::ConfigLayerSource;
    use core_test_support::PathBufExt;
    use core_test_support::PathExt;
    use hooks_api::HookConfigLayerEntry;
    use hooks_api::HookConfigLayerStack;
    use hooks_api::SharedHookRuntime;
    use mcp_service_api::McpConnectionRuntime;
    use mcp_service_api::McpChildShutdownReason;
    use mcp_service_api::McpRuntimeFuture;
    use mcp_service_api::McpToolRuntime;
    use mcp_types::McpTool;
    use mcp_types::ToolInfo;
    use pretty_assertions::assert_eq;
    use protocol::mcp::CallToolResult;
    use protocol::mcp::ListResourceTemplatesResult;
    use protocol::mcp::ListResourcesResult;
    use protocol::mcp::PaginatedRequestParams;
    use protocol::mcp::ReadResourceRequestParams;
    use protocol::mcp::ReadResourceResult;
    use protocol::mcp::RequestId;
    use protocol::mcp::Resource;
    use protocol::mcp::ResourceTemplate;
    use protocol::protocol::McpStartupFailure;
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::Duration;
    use tool_service_api::ToolCall;
    use tool_service_api::ToolCallOutcome;
    use tool_service_api::ToolCallSource;
    use tool_service_api::ToolName;
    use tool_service_api::ToolPayload;

    fn mcp_tool_info() -> ToolInfo {
        ToolInfo {
            server_name: "demo".to_string(),
            supports_parallel_tool_calls: false,
            server_origin: Some("demo-origin".to_string()),
            callable_name: "echo".to_string(),
            callable_namespace: "mcp__demo__".to_string(),
            namespace_description: None,
            tool: McpTool::new(
                "echo",
                "demo echo tool",
                json!({"type": "object", "properties": {"text": {"type": "string"}}}),
            ),
            connector_id: None,
            connector_name: None,
        }
    }

    struct FakeMcpConnectionRuntime {
        tools: Vec<ToolInfo>,
        call_result: CallToolResult,
        shutdown_started: Option<Arc<std::sync::atomic::AtomicBool>>,
        shutdown_hangs: bool,
    }

    impl FakeMcpConnectionRuntime {
        fn snapshot_runtime(&self) -> Arc<dyn McpConnectionRuntime> {
            Arc::new(Self {
                tools: self.tools.clone(),
                call_result: self.call_result.clone(),
                shutdown_started: self.shutdown_started.clone(),
                shutdown_hangs: self.shutdown_hangs,
            })
        }
    }

    impl McpToolRuntime for FakeMcpConnectionRuntime {
        fn call_tool<'a>(
            &'a self,
            _server: &'a str,
            _tool: &'a str,
            _arguments: Option<serde_json::Value>,
            _meta: Option<serde_json::Value>,
        ) -> McpRuntimeFuture<'a, anyhow::Result<CallToolResult>> {
            let result = self.call_result.clone();
            Box::pin(async move { Ok(result) })
        }

        fn server_origin(&self, _server_name: &str) -> Option<String> {
            None
        }

        fn server_pollutes_memory(&self, _server_name: &str) -> bool {
            false
        }

        fn server_supports_sandbox_state_meta_capability<'a>(
            &'a self,
            _server_name: &'a str,
        ) -> McpRuntimeFuture<'a, anyhow::Result<bool>> {
            Box::pin(async { Ok(false) })
        }
    }

    impl McpConnectionRuntime for FakeMcpConnectionRuntime {
        fn has_servers(&self) -> bool {
            !self.tools.is_empty()
        }

        fn snapshot(&self) -> Arc<dyn McpConnectionRuntime> {
            self.snapshot_runtime()
        }

        fn set_approval_policy(&self, _approval_policy: &config_types::Constrained<AskForApproval>) {
        }

        fn set_permission_profile(&self, _permission_profile: PermissionProfile) {}

        fn elicitations_auto_deny(&self) -> bool {
            false
        }

        fn set_elicitations_auto_deny(&self, _auto_deny: bool) {}

        fn resolve_elicitation<'a>(
            &'a self,
            _server_name: String,
            _id: RequestId,
            _response: ElicitationResponse,
        ) -> McpRuntimeFuture<'a, anyhow::Result<()>> {
            Box::pin(async { Ok(()) })
        }

        fn list_all_tools<'a>(&'a self) -> McpRuntimeFuture<'a, Vec<ToolInfo>> {
            let tools = self.tools.clone();
            Box::pin(async move { tools })
        }

        fn list_tools_for_server<'a>(
            &'a self,
            server_name: &'a str,
        ) -> McpRuntimeFuture<'a, Vec<ToolInfo>> {
            let tools = self
                .tools
                .iter()
                .filter(|tool| tool.server_name == server_name)
                .cloned()
                .collect::<Vec<_>>();
            Box::pin(async move { tools })
        }

        fn wait_for_server_ready<'a>(
            &'a self,
            _server_name: &'a str,
            _timeout: Duration,
        ) -> McpRuntimeFuture<'a, bool> {
            Box::pin(async { true })
        }

        fn required_startup_failures<'a>(
            &'a self,
            _required_servers: &'a [String],
        ) -> McpRuntimeFuture<'a, Vec<McpStartupFailure>> {
            Box::pin(async { Vec::new() })
        }

        fn list_all_resources<'a>(
            &'a self,
        ) -> McpRuntimeFuture<'a, HashMap<String, Vec<Resource>>> {
            Box::pin(async { HashMap::new() })
        }

        fn list_all_resource_templates<'a>(
            &'a self,
        ) -> McpRuntimeFuture<'a, HashMap<String, Vec<ResourceTemplate>>> {
            Box::pin(async { HashMap::new() })
        }

        fn list_resources<'a>(
            &'a self,
            _server: &'a str,
            _params: Option<PaginatedRequestParams>,
        ) -> McpRuntimeFuture<'a, anyhow::Result<ListResourcesResult>> {
            Box::pin(async {
                Ok(ListResourcesResult {
                    resources: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn list_resource_templates<'a>(
            &'a self,
            _server: &'a str,
            _params: Option<PaginatedRequestParams>,
        ) -> McpRuntimeFuture<'a, anyhow::Result<ListResourceTemplatesResult>> {
            Box::pin(async {
                Ok(ListResourceTemplatesResult {
                    resource_templates: Vec::new(),
                    next_cursor: None,
                })
            })
        }

        fn read_resource<'a>(
            &'a self,
            _server: &'a str,
            _params: ReadResourceRequestParams,
        ) -> McpRuntimeFuture<'a, anyhow::Result<ReadResourceResult>> {
            Box::pin(async { Ok(ReadResourceResult { contents: Vec::new() }) })
        }

        fn shutdown<'a>(
            &'a mut self,
            _reason: mcp_service_api::McpChildShutdownReason,
        ) -> McpRuntimeFuture<'a, ()> {
            if let Some(started) = self.shutdown_started.clone() {
                started.store(true, std::sync::atomic::Ordering::SeqCst);
            }
            if self.shutdown_hangs {
                return Box::pin(std::future::pending());
            }
            Box::pin(async {})
        }
    }

    fn install_real_tool_service(session: &mut Session) {
        let runtime = std::sync::Weak::<crate::ThreadService>::new();
        session.services.tool_service = Arc::new(tool_service::ToolService::new(
            Arc::clone(&session.services.approval_service),
            Arc::clone(&session.services.command_service_api),
            Arc::clone(&session.services.goal_service),
            Arc::clone(&session.services.mcp_service),
            Arc::new(permissions_service::PermissionsService),
            runtime,
        ));
    }

    fn install_post_tool_use_capture_hook(
        session: &mut Session,
        home: &Path,
        matcher: &str,
        capture_path: &Path,
    ) {
        let command = format!("cat > '{}'", capture_path.display());
        let hooks_json = json!({
            "hooks": {
                "PostToolUse": [{
                    "matcher": matcher,
                    "hooks": [{"type": "command", "command": command}]
                }]
            }
        });
        std::fs::write(home.join("hooks.json"), hooks_json.to_string())
            .expect("write hooks.json");
        let layer = HookConfigLayerEntry::new_with_hooks_config_folder(
            ConfigLayerSource::User {
                file: home.join("config.toml").abs(),
                profile: None,
            },
            toml::Value::Table(Default::default()),
            Some(home.abs()),
            false,
        );
        let stack = HookConfigLayerStack::new(vec![layer], /*allow_managed_hooks_only*/ false, None);
        let runtime: SharedHookRuntime = Arc::new(Hooks::new(hooks::HooksConfig {
            feature_enabled: true,
            bypass_hook_trust: true,
            config_layer_stack: Some(stack),
            shell_program: Some("/bin/sh".to_string()),
            shell_args: vec!["-c".to_string()],
            ..hooks::HooksConfig::default()
        }));
        *session.services.hooks.write().expect("hooks lock") = runtime;
    }

    fn arc_session_and_turn(
        session: Session,
        mut turn: TurnContext,
    ) -> (Arc<Session>, Arc<TurnContext>) {
        let session = Arc::new(session);
        let _ = session.self_weak.set(Arc::downgrade(&session));
        turn.session = Arc::downgrade(&session);
        let turn = Arc::new(turn);
        let _ = turn.self_weak.set(Arc::downgrade(&turn));
        (session, turn)
    }

    async fn dispatch_with_mcp_tools(
        session: Arc<Session>,
        turn: Arc<TurnContext>,
        mcp_tools: Vec<ToolInfo>,
        call: ToolCall,
    ) -> Result<ToolCallOutcome, FunctionCallError> {
        let session_capability: Arc<dyn thread_service_api::ThreadContextCapability> =
            Arc::clone(&session) as Arc<dyn thread_service_api::ThreadContextCapability>;
        let tool_inputs = Arc::new(crate::session::turn::TurnToolInputs {
            session_capability: Arc::downgrade(&session_capability),
            mcp_tools,
            deferred_mcp_tools: Vec::new(),
            expose_model_visible_tools: true,
        });
        let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
        let call_id = call.call_id.clone();
        crate::session::turn::dispatch_tool_call(
            Arc::clone(&session.services.tool_service),
            Arc::clone(&session),
            Arc::clone(&turn),
            tool_inputs,
            tracker,
            call,
            call_id,
            ToolCallSource::Direct,
            model_service_api::unavailable_model_attempt_context(),
            CancellationToken::new(),
        )
        .await
    }

    fn mcp_call(call_id: &str, arguments: serde_json::Value) -> ToolCall {
        ToolCall {
            call_id: call_id.to_string(),
            tool_name: ToolName::namespaced("mcp__demo__", "echo"),
            payload: ToolPayload::Function {
                arguments: arguments.to_string(),
            },
        }
    }

    #[tokio::test]
    async fn mcp_tool_call_post_tool_use_payload_carries_tool_input_and_result() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        let tool = mcp_tool_info();
        let call_result = CallToolResult {
            content: vec![json!({"type": "text", "text": "mcp-echo-ok"})],
            structured_content: None,
            is_error: Some(false),
            meta: None,
        };
        *session.services.mcp_connection_manager.write().await = Box::new(
            FakeMcpConnectionRuntime {
                tools: vec![tool.clone()],
                call_result: call_result.clone(),
                shutdown_started: None,
                shutdown_hangs: false,
            },
        );
        install_real_tool_service(&mut session);
        // Auto-approval lets the real McpService run the call without asking
        // the (headless) session for a permission decision.
        turn_raw.approval_policy.set(AskForApproval::Never).expect("set approval policy");
        turn_raw.permission_profile = PermissionProfile::Disabled;
        let capture = home.path().join("post-tool-use-capture.json");
        install_post_tool_use_capture_hook(&mut session, home.path(), "mcp__demo__echo", &capture);
        let (session, turn) = arc_session_and_turn(session, turn_raw);

        let outcome = dispatch_with_mcp_tools(
            Arc::clone(&session),
            Arc::clone(&turn),
            vec![tool],
            mcp_call("call-mcp-1", json!({"text": "hi"})),
        )
        .await
        .expect("MCP tool call should dispatch");
        let ToolCallOutcome::ReturnToModel(output) = outcome;
        let response = output.result.to_response_item("call-mcp-1", &output.payload);
        let text = match response {
            ResponseInputItem::FunctionCallOutput { output, .. } => {
                output.body.to_text().unwrap_or_default()
            }
            other => panic!("unexpected MCP response item: {other:?}"),
        };
        assert!(text.contains("mcp-echo-ok"), "{text}");

        let captured = std::fs::read_to_string(&capture)
            .expect("PostToolUse hook must run for the MCP tool call");
        let payload: serde_json::Value =
            serde_json::from_str(&captured).expect("hook stdin must be JSON");
        assert_eq!(payload["hook_event_name"], "PostToolUse");
        assert_eq!(payload["tool_name"], "mcp__demo__echo");
        assert_eq!(payload["tool_use_id"], "call-mcp-1");
        assert_eq!(payload["tool_input"], json!({"text": "hi"}));
        assert_eq!(
            payload["tool_response"],
            serde_json::to_value(&call_result).expect("serialize call result")
        );
    }

    #[tokio::test]
    async fn mcp_resource_tool_does_not_emit_post_tool_use_payload() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        *session.services.mcp_connection_manager.write().await = Box::new(
            FakeMcpConnectionRuntime {
                tools: vec![mcp_tool_info()],
                call_result: CallToolResult {
                    content: Vec::new(),
                    structured_content: None,
                    is_error: Some(false),
                    meta: None,
                },
                shutdown_started: None,
                shutdown_hangs: false,
            },
        );
        install_real_tool_service(&mut session);
        turn_raw.approval_policy.set(AskForApproval::Never).expect("set approval policy");
        turn_raw.permission_profile = PermissionProfile::Disabled;
        let capture = home.path().join("resource-post-tool-use-capture.json");
        install_post_tool_use_capture_hook(&mut session, home.path(), "*", &capture);
        let (session, turn) = arc_session_and_turn(session, turn_raw);

        let outcome = dispatch_with_mcp_tools(
            Arc::clone(&session),
            Arc::clone(&turn),
            vec![mcp_tool_info()],
            ToolCall {
                call_id: "call-resource-1".to_string(),
                tool_name: ToolName::plain("list_mcp_resources"),
                payload: ToolPayload::Function {
                    arguments: "{}".to_string(),
                },
            },
        )
        .await
        .expect("list_mcp_resources should dispatch");
        assert!(matches!(outcome, ToolCallOutcome::ReturnToModel(_)));
        assert!(
            !capture.exists(),
            "MCP resource tools must not emit a PostToolUse payload"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn config_refresh_bounds_shutdown_of_previous_mcp_manager() {
        let (mut session, turn_context) = make_session_and_context().await;
        session.services.mcp_auth_runtime = Arc::new(mcp_service_api::DisabledMcpAuthRuntime);
        let shutdown_started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        *session.services.mcp_connection_manager.write().await = Box::new(
            FakeMcpConnectionRuntime {
                tools: vec![mcp_tool_info()],
                call_result: CallToolResult {
                    content: Vec::new(),
                    structured_content: None,
                    is_error: Some(false),
                    meta: None,
                },
                shutdown_started: Some(Arc::clone(&shutdown_started)),
                shutdown_hangs: true,
            },
        );

        tokio::time::timeout(
            Duration::from_secs(MCP_SHUTDOWN_TIMEOUT_SECS + 1),
            async {
                session
                    .refresh_mcp_servers_now(
                        &turn_context,
                        HashMap::new(),
                        config_types::OAuthCredentialsStoreMode::Auto,
                        None,
                    )
                    .await
                    .expect("refresh should succeed");
            },
        )
        .await
        .expect("config refresh must bound shutdown of the previous MCP manager");
        assert!(
            shutdown_started.load(std::sync::atomic::Ordering::SeqCst),
            "config refresh must reach the previous MCP manager shutdown"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn config_refresh_times_out_when_a_read_guard_blocks_the_manager_write_lock() {
        let (mut session, turn_context) = make_session_and_context().await;
        session.services.mcp_auth_runtime = Arc::new(mcp_service_api::DisabledMcpAuthRuntime);
        let old_token = session.mcp_startup_cancellation_token().await;
        let shutdown_started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        *session.services.mcp_connection_manager.write().await = Box::new(
            FakeMcpConnectionRuntime {
                tools: vec![mcp_tool_info()],
                call_result: CallToolResult {
                    content: Vec::new(),
                    structured_content: None,
                    is_error: Some(false),
                    meta: None,
                },
                shutdown_started: Some(Arc::clone(&shutdown_started)),
                shutdown_hangs: true,
            },
        );

        let read_guard = session.services.mcp_connection_manager.read().await;
        let started = tokio::time::Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(MCP_MANAGER_WRITE_LOCK_TIMEOUT_SECS + 1),
            session.refresh_mcp_servers_now(
                &turn_context,
                HashMap::new(),
                config_types::OAuthCredentialsStoreMode::Auto,
                None,
            ),
        )
        .await
        .expect("refresh must not wait forever for the manager write lock");

        assert!(
            matches!(result, Err(ProtocolErr::Timeout)),
            "refresh must return a retryable timeout when the write lock is blocked: {result:?}"
        );
        assert_eq!(
            started.elapsed(),
            Duration::from_secs(MCP_MANAGER_WRITE_LOCK_TIMEOUT_SECS),
            "refresh must wait for the configured bounded lock timeout"
        );
        assert!(
            !old_token.is_cancelled(),
            "a timed-out refresh must not cancel the existing startup token"
        );
        assert!(
            !shutdown_started.load(std::sync::atomic::Ordering::SeqCst),
            "a timed-out refresh must not shut down the existing manager"
        );
        drop(read_guard);
        let tools = session.list_all_mcp_tools().await;
        assert_eq!(
            tools.len(),
            1,
            "the existing manager must remain usable after the failed refresh"
        );
        assert_eq!(tools[0].server_name, "demo");
        assert_eq!(tools[0].callable_name, "echo");
        assert_eq!(tools[0].tool.name, "echo");
        assert_eq!(tools[0].tool.description.as_deref(), Some("demo echo tool"));
        assert_eq!(
            tools[0].tool.input_schema,
            json!({"type": "object", "properties": {"text": {"type": "string"}}})
        );
    }

    #[tokio::test(start_paused = true)]
    async fn shutdown_mcp_connection_runtime_bounds_a_stalled_manager() {
        let shutdown_started = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut manager: Box<dyn McpConnectionRuntime> = Box::new(FakeMcpConnectionRuntime {
            tools: vec![mcp_tool_info()],
            call_result: CallToolResult {
                content: Vec::new(),
                structured_content: None,
                is_error: Some(false),
                meta: None,
            },
            shutdown_started: Some(Arc::clone(&shutdown_started)),
            shutdown_hangs: true,
        });

        tokio::time::timeout(
            Duration::from_secs(MCP_SHUTDOWN_TIMEOUT_SECS + 1),
            async {
                shutdown_mcp_connection_runtime(
                    &mut manager,
                    McpChildShutdownReason::ConfigRefresh,
                    "test",
                )
                .await;
            },
        )
        .await
        .expect("MCP shutdown helper must bound a stalled manager");
        assert!(shutdown_started.load(std::sync::atomic::Ordering::SeqCst));
    }
}
