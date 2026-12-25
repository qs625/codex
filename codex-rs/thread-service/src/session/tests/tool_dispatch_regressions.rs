// Regression coverage for T68-44 (P1-1, P1-2, P2-1, P2-2, P2-4, P2-5).
//
// These tests run inside the `thread-service` lib target (the only Rust test
// job in CI that executes these crates) so they must drive the real
// `tool-service` dispatch through the `thread-service` session fixtures.
mod tool_dispatch_regressions {
    use super::*;
    use crate::stream_events_utils::InFlightToolResult;
    use crate::stream_events_utils::scoped_model_stream_item_id;
    use crate::test_support::PassthroughSandboxRuntime;
    use crate::tool_parallel::ToolParallelGate;
    use config_types::ConfigLayerSource;
    use core_test_support::PathBufExt;
    use core_test_support::PathExt;
    use hooks_api::HookConfigLayerEntry;
    use hooks_api::HookConfigLayerStack;
    use hooks_api::SharedHookRuntime;
    use pretty_assertions::assert_eq;
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::sync::atomic::AtomicBool;
    use std::sync::atomic::Ordering;
    use std::time::Duration;
    use tool_service_api::ErasedToolArgumentDiffConsumer;
    use tool_service_api::ToolCall;
    use tool_service_api::ToolCallOutcome;
    use tool_service_api::ToolDiffConsumerRequest;
    use tool_service_api::ToolDispatchRequest;
    use tool_service_api::ToolName;
    use tool_service_api::ToolParallelRequest;
    use tool_service_api::ToolServiceApi;
    use tool_service_api::ToolServiceFuture;
    use tool_service_api::ToolSpec;
    use tool_service_api::ToolSpecRequest;

    fn install_real_tool_service_for_test(session: &mut Session, _turn: &TurnContext) {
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

    fn arc_session_and_turn_for_test(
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

    fn hook_output_command(output: &serde_json::Value) -> String {
        format!("cat >/dev/null; echo '{output}'")
    }

    fn install_hooks(session: &mut Session, home: &Path, hooks_json: serde_json::Value) {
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
        let runtime: SharedHookRuntime = Arc::new(Hooks::new(HooksConfig {
            feature_enabled: true,
            bypass_hook_trust: true,
            config_layer_stack: Some(stack),
            shell_program: Some("/bin/sh".to_string()),
            shell_args: vec!["-c".to_string()],
            ..HooksConfig::default()
        }));
        *session.services.hooks.write().expect("hooks lock") = runtime;
    }

    fn exec_command_fixture(
        session: &mut Session,
        turn: &mut TurnContext,
    ) {
        install_real_tool_service_for_test(session, turn);
        turn.permission_profile = PermissionProfile::Disabled;
        turn.approval_policy
            .set(AskForApproval::OnFailure)
            .expect("set approval policy");
        session.services.sandbox_runtime = Arc::new(PassthroughSandboxRuntime);
    }

    #[tokio::test]
    async fn pretool_use_hook_blocks_exec_command_before_handler_runs() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        exec_command_fixture(&mut session, &mut turn_raw);
        let deny = json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "deny",
                "permissionDecisionReason": "blocked by test hook"
            }
        });
        install_hooks(
            &mut session,
            home.path(),
            json!({
                "hooks": {
                    "PreToolUse": [{
                        "matcher": "^Bash$",
                        "hooks": [{"type": "command", "command": hook_output_command(&deny)}]
                    }]
                }
            }),
        );
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let workdir = tempfile::tempdir().expect("workdir");
        let marker = workdir.path().join("blocked-marker.txt");
        let result = dispatch_exec_command_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "pre-hook-block-call",
            json!({
                "cmd": format!("touch {}", marker.display()),
                "workdir": workdir.path().to_string_lossy().to_string(),
            }),
        )
        .await;
        let Err(FunctionCallError::RespondToModel(message)) = result else {
            panic!("expected PreToolUse block error");
        };
        assert!(message.contains("blocked by test hook"), "{message}");
        assert!(
            message.contains("Command blocked by PreToolUse hook"),
            "{message}"
        );
        assert!(
            !marker.exists(),
            "PreToolUse block must prevent the handler from running"
        );
    }

    #[tokio::test]
    async fn pretool_use_hook_updated_input_rewrites_exec_command() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        exec_command_fixture(&mut session, &mut turn_raw);
        let allow = json!({
            "hookSpecificOutput": {
                "hookEventName": "PreToolUse",
                "permissionDecision": "allow",
                "updatedInput": {"command": "echo rewritten-output"}
            }
        });
        install_hooks(
            &mut session,
            home.path(),
            json!({
                "hooks": {
                    "PreToolUse": [{
                        "matcher": "^Bash$",
                        "hooks": [{"type": "command", "command": hook_output_command(&allow)}]
                    }]
                }
            }),
        );
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let workdir = tempfile::tempdir().expect("workdir");
        let output = dispatch_exec_command_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "pre-hook-rewrite-call",
            json!({
                "cmd": "echo original-output",
                "workdir": workdir.path().to_string_lossy().to_string(),
            }),
        )
        .await
        .expect("rewritten command should run");
        assert!(output.contains("rewritten-output"), "{output}");
        assert!(!output.contains("original-output"), "{output}");
    }

    #[tokio::test]
    async fn post_tool_use_hook_replaces_exec_command_output() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        exec_command_fixture(&mut session, &mut turn_raw);
        let block = json!({
            "decision": "block",
            "reason": "post-hook-replaced-output"
        });
        install_hooks(
            &mut session,
            home.path(),
            json!({
                "hooks": {
                    "PostToolUse": [{
                        "matcher": "^Bash$",
                        "hooks": [{"type": "command", "command": hook_output_command(&block)}]
                    }]
                }
            }),
        );
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let workdir = tempfile::tempdir().expect("workdir");
        let output = dispatch_exec_command_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "post-hook-replace-call",
            json!({
                "cmd": "echo hi",
                "workdir": workdir.path().to_string_lossy().to_string(),
            }),
        )
        .await
        .expect("exec_command should succeed");
        assert_eq!(output, "post-hook-replaced-output");
    }

    #[tokio::test]
    async fn tool_parallel_gate_serializes_non_parallel_calls() {
        let gate = ToolParallelGate::new();
        let read_one = gate.acquire(/*supports_parallel*/ true).await;
        let read_two = gate.acquire(/*supports_parallel*/ true).await;
        assert!(
            timeout(Duration::from_millis(50), gate.acquire(false))
                .await
                .is_err(),
            "a non-parallel call must wait for in-flight parallel calls"
        );
        drop(read_two);
        drop(read_one);
        let write = gate.acquire(/*supports_parallel*/ false).await;
        assert!(
            timeout(Duration::from_millis(50), gate.acquire(true))
                .await
                .is_err(),
            "a parallel call must wait behind a non-parallel call"
        );
        drop(write);
        let _ = timeout(Duration::from_secs(1), gate.acquire(true))
            .await
            .expect("gate should reopen after the write guard drops");
    }

    struct FakeToolService {
        started: Arc<AtomicBool>,
        hold_open: bool,
    }

    impl ToolServiceApi for FakeToolService {
        fn model_visible_specs(&self, _request: ToolSpecRequest<'_>) -> Vec<ToolSpec> {
            Vec::new()
        }

        fn create_diff_consumer(
            &self,
            _request: ToolDiffConsumerRequest<'_>,
        ) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> {
            None
        }

        fn tool_supports_parallel(&self, _request: ToolParallelRequest<'_>) -> bool {
            false
        }

        fn dispatch_tool(
            &self,
            _request: ToolDispatchRequest<'_>,
        ) -> ToolServiceFuture<'_, Result<ToolCallOutcome, FunctionCallError>> {
            let started = Arc::clone(&self.started);
            let hold_open = self.hold_open;
            Box::pin(async move {
                started.store(true, Ordering::SeqCst);
                if hold_open {
                    std::future::pending::<()>().await;
                }
                Err(FunctionCallError::RespondToModel(
                    "fake-tool-done".to_string(),
                ))
            })
        }
    }

    fn tool_call_item(call_id: &str, name: &str) -> ResponseItem {
        ResponseItem::FunctionCall {
            id: None,
            name: name.to_string(),
            namespace: None,
            arguments: "{}".to_string(),
            call_id: call_id.to_string(),
        }
    }

    fn handle_ctx(
        session: Arc<Session>,
        turn: Arc<TurnContext>,
        cancellation_token: CancellationToken,
    ) -> HandleOutputCtx {
        HandleOutputCtx {
            sess: Arc::clone(&session),
            turn_context: Arc::clone(&turn),
            turn_store: Arc::new(extension_api::ExtensionData::new(turn.sub_id.clone())),
            tool_inputs: test_tool_inputs(Arc::clone(&session), Arc::clone(&turn)),
            turn_diff_tracker: Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new())),
            cancellation_token,
            sampling_attempt_id: "attempt-a".to_string(),
            assistant_message_display_id: None,
            suppress_assistant_message_display: false,
            compact_summary_display_usable: true,
            attempt_context: model_service_api::unavailable_model_attempt_context(),
            tool_parallel_gate: Arc::new(ToolParallelGate::new()),
        }
    }

    fn response_item_output_text(item: &ResponseItem) -> String {
        match item {
            ResponseItem::FunctionCallOutput { output, .. }
            | ResponseItem::CustomToolCallOutput { output, .. } => {
                output.body.to_text().unwrap_or_default()
            }
            other => panic!("unexpected response item: {other:?}"),
        }
    }

    #[tokio::test]
    async fn handle_output_item_done_starts_tool_before_future_is_polled() {
        let started = Arc::new(AtomicBool::new(false));
        let home = tempfile::tempdir().expect("home");
        let (mut session, turn_raw) = make_session_and_context_in_home(home.path()).await;
        session.services.tool_service = Arc::new(FakeToolService {
            started: Arc::clone(&started),
            hold_open: false,
        });
        attach_thread_persistence(&mut session).await;
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let mut ctx = handle_ctx(
            Arc::clone(&session),
            Arc::clone(&turn),
            CancellationToken::new(),
        );
        let output = handle_output_item_done(&mut ctx, tool_call_item("call-spawn", "fake_tool"), None)
            .await
            .expect("tool call should be handled");
        assert!(output.needs_follow_up);
        let fut = output.tool_future.expect("in-flight tool future");
        timeout(Duration::from_secs(2), async {
            while !started.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("tool dispatch must start before the in-flight future is polled");
        let result = fut.await.expect("in-flight future result");
        let InFlightToolResult::ReturnToModel(item) = result else {
            panic!("expected ReturnToModel");
        };
        let text = response_item_output_text(&item);
        assert!(text.contains("fake-tool-done"), "{text}");
    }

    #[tokio::test]
    async fn cancelling_turn_token_aborts_in_flight_tool() {
        let started = Arc::new(AtomicBool::new(false));
        let home = tempfile::tempdir().expect("home");
        let (mut session, turn_raw) = make_session_and_context_in_home(home.path()).await;
        session.services.tool_service = Arc::new(FakeToolService {
            started: Arc::clone(&started),
            hold_open: true,
        });
        attach_thread_persistence(&mut session).await;
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let token = CancellationToken::new();
        let mut ctx = handle_ctx(
            Arc::clone(&session),
            Arc::clone(&turn),
            token.clone(),
        );
        let output = handle_output_item_done(&mut ctx, tool_call_item("call-cancel", "fake_tool"), None)
            .await
            .expect("tool call should be handled");
        let fut = output.tool_future.expect("in-flight tool future");
        timeout(Duration::from_secs(2), async {
            while !started.load(Ordering::SeqCst) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("tool dispatch should have started");
        token.cancel();
        let result = timeout(Duration::from_secs(2), fut)
            .await
            .expect("cancellation should resolve the in-flight future")
            .expect("in-flight future result");
        let InFlightToolResult::ReturnToModel(item) = result else {
            panic!("expected ReturnToModel");
        };
        let text = response_item_output_text(&item);
        assert!(text.contains("aborted by user"), "{text}");
    }

    #[tokio::test]
    async fn exec_command_intercepted_apply_patch_updates_turn_diff() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        exec_command_fixture(&mut session, &mut turn_raw);
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let workdir = tempfile::tempdir().expect("workdir");
        let command =
            "apply_patch <<'EOF'\n*** Begin Patch\n*** Add File: foo.txt\n+hello from exec\n*** End Patch\nEOF\n";
        let tool_inputs = test_tool_inputs(Arc::clone(&session), Arc::clone(&turn));
        let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
        let outcome = crate::session::turn::dispatch_tool_call(
            Arc::clone(&session.services.tool_service),
            Arc::clone(&session),
            Arc::clone(&turn),
            tool_inputs,
            Arc::clone(&tracker),
            ToolCall {
                call_id: "exec-patch-call".to_string(),
                tool_name: ToolName::plain("exec_command"),
                payload: ToolPayload::Function {
                    arguments: json!({
                        "cmd": command,
                        "workdir": workdir.path().to_string_lossy().to_string(),
                    })
                    .to_string(),
                },
            },
            "exec-patch-call".to_string(),
            ToolCallSource::Direct,
            model_service_api::unavailable_model_attempt_context(),
            CancellationToken::new(),
        )
        .await
        .expect("exec_command apply_patch dispatch");
        assert!(matches!(outcome, ToolCallOutcome::ReturnToModel(_)));
        assert_eq!(
            std::fs::read_to_string(workdir.path().join("foo.txt")).expect("patched file"),
            "hello from exec\n"
        );
        let diff = tracker
            .lock()
            .await
            .get_unified_diff()
            .expect("exec_command apply_patch must update the turn diff tracker");
        assert!(diff.contains("foo.txt"), "{diff}");
    }

    #[tokio::test]
    async fn ephemeral_apply_patch_error_stays_respond_to_model() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        let mut config = (*turn_raw.config).clone();
        config.ephemeral = true;
        turn_raw.config = Arc::new(config);
        install_real_tool_service_for_test(&mut session, &turn_raw);
        assert!(
            session.live_thread().is_none() && turn_raw.config.ephemeral,
            "test must be ephemeral"
        );
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let result = dispatch_tool_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "call-bad-patch",
            ToolName::plain("apply_patch"),
            ToolCallSource::Direct,
            ToolPayload::Custom {
                input: "not a patch".to_string(),
            },
        )
        .await;
        match result {
            Err(FunctionCallError::RespondToModel(message)) => {
                assert!(
                    message.contains("apply_patch verification failed"),
                    "{message}"
                );
            }
            _ => panic!("expected RespondToModel apply_patch error, not Fatal"),
        }
    }

    #[tokio::test]
    async fn builtin_tool_display_ids_are_attempt_scoped() {
        let home = tempfile::tempdir().expect("home");
        let (mut session, turn_raw) = make_session_and_context_in_home(home.path()).await;
        install_real_tool_service_for_test(&mut session, &turn_raw);
        let (sender, rx) = async_channel::unbounded();
        session.tx_event = sender;
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        let tool_inputs = test_tool_inputs(Arc::clone(&session), Arc::clone(&turn));
        let tracker = Arc::new(tokio::sync::Mutex::new(TurnDiffTracker::new()));
        let mut expected_ids = Vec::new();
        for attempt in ["attempt-a", "attempt-b"] {
            let display_id = scoped_model_stream_item_id(attempt, "call-shared");
            expected_ids.push(display_id.clone());
            let outcome = crate::session::turn::dispatch_tool_call(
                Arc::clone(&session.services.tool_service),
                Arc::clone(&session),
                Arc::clone(&turn),
                Arc::clone(&tool_inputs),
                Arc::clone(&tracker),
                ToolCall {
                    call_id: "call-shared".to_string(),
                    tool_name: ToolName::plain("list_commands"),
                    payload: ToolPayload::Function {
                        arguments: "{}".to_string(),
                    },
                },
                display_id,
                ToolCallSource::Direct,
                model_service_api::unavailable_model_attempt_context(),
                CancellationToken::new(),
            )
            .await
            .expect("list_commands dispatch");
            assert!(matches!(outcome, ToolCallOutcome::ReturnToModel(_)));
        }
        let mut completed_ids = Vec::new();
        timeout(Duration::from_secs(2), async {
            loop {
                let event = rx.recv().await.expect("event channel");
                if let EventMsg::BuiltinToolCallCompleted(display) = event.msg {
                    completed_ids.push(display.id);
                    if completed_ids.len() == 2 {
                        break;
                    }
                }
            }
        })
        .await
        .expect("two completed builtin tool display events");
        assert_eq!(completed_ids, expected_ids);
        assert_ne!(completed_ids[0], completed_ids[1]);
    }

    fn tool_call_counter_value(
        snapshot: &ResourceMetrics,
        tool: &str,
        success: &str,
    ) -> u64 {
        let metric = find_metric(snapshot, metrics_api::TOOL_CALL_COUNT_METRIC);
        let sum = match metric.data() {
            AggregatedMetrics::U64(data) => match data {
                MetricData::Sum(sum) => sum,
                _ => panic!("unexpected counter aggregation"),
            },
            _ => panic!("unexpected counter data type"),
        };
        let mut total = 0u64;
        for point in sum.data_points() {
            let attrs: BTreeMap<String, String> = point
                .attributes()
                .map(|kv| {
                    (kv.key.as_str().to_string(), kv.value.as_str().to_string())
                })
                .collect();
            if attrs.get("tool").map(String::as_str) == Some(tool)
                && attrs.get("success").map(String::as_str) == Some(success)
            {
                total += point.value();
            }
        }
        total
    }

    #[tokio::test]
    async fn tool_dispatch_records_telemetry_and_turn_tool_call_count() {
        let home = tempfile::tempdir().expect("home");
        let telemetry = test_session_telemetry_without_metadata();
        let shared: session_telemetry_api::SharedSessionTelemetry = Arc::new(telemetry.clone());
        let (mut session, mut turn_raw) = make_session_and_context_in_home(home.path()).await;
        install_real_tool_service_for_test(&mut session, &turn_raw);
        session.services.session_telemetry = Arc::clone(&shared);
        turn_raw.session_telemetry = shared;
        let (session, turn) = arc_session_and_turn_for_test(session, turn_raw);
        register_active_turn_for_test(&session, &turn).await;

        dispatch_tool_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "call-list",
            ToolName::plain("list_commands"),
            ToolCallSource::Direct,
            ToolPayload::Function {
                arguments: "{}".to_string(),
            },
        )
        .await
        .expect("list_commands dispatch");

        let unknown = dispatch_tool_via_tool_service(
            Arc::clone(&session),
            Arc::clone(&turn),
            "call-unknown",
            ToolName::plain("no_such_tool"),
            ToolCallSource::Direct,
            ToolPayload::Function {
                arguments: "{}".to_string(),
            },
        )
        .await;
        assert!(matches!(
            unknown,
            Err(FunctionCallError::RespondToModel(_))
        ));

        let snapshot = telemetry.snapshot_metrics().expect("metrics snapshot");
        assert_eq!(
            tool_call_counter_value(&snapshot, "list_commands", "true"),
            1
        );
        assert_eq!(
            tool_call_counter_value(&snapshot, "no_such_tool", "false"),
            1
        );
        let turn_state = {
            let active = session.active_turn.lock().await;
            Arc::clone(
                &active
                    .as_ref()
                    .expect("active turn registered")
                    .turn_state,
            )
        };
        assert_eq!(turn_state.lock().await.tool_calls, 2);
    }
}
