use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;

use pretty_assertions::assert_eq;
use protocol::protocol::SessionSource;
use rollout_trace::ExecutionStatus;
use rollout_trace::ThreadStartedTraceMetadata;
use rollout_trace::ToolCallRequester;
use tempfile::TempDir;

use crate::session::session::Session;
use crate::session::tests::dispatch_tool_via_tool_service;
use crate::session::tests::make_session_and_context;
use crate::session::turn_context::TurnContext;
use tool_service_api::FunctionCallError;
use tool_service_api::ToolCallSource;
use tool_service_api::ToolPayload;

#[tokio::test]
async fn dispatch_lifecycle_trace_records_direct_and_code_mode_requesters() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let (mut session, mut turn) = make_session_and_context().await;
    // This test exercises real dispatch and its trace; the default fixture
    // deliberately installs a service that rejects every tool.
    install_real_tools(&mut session, &turn);
    attach_test_trace(&mut session, &turn, temp.path())?;
    session.services.rollout_thread_trace.start_code_cell_trace(
        turn.sub_id.as_str(),
        "cell-1",
        "call-code",
        "await tools.test_tool({})",
    );

    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    turn.session = Arc::downgrade(&session);
    let turn = Arc::new(turn);
    let _ = turn.self_weak.set(Arc::downgrade(&turn));
    dispatch_tool_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn),
        "direct-call",
        tool_service_api::ToolName::plain("list_commands"),
        ToolCallSource::Direct,
        ToolPayload::Function {
            arguments: r#"{}"#.to_string(),
        },
    )
    .await?;
    dispatch_tool_via_tool_service(
        session,
        turn,
        "code-mode-call",
        tool_service_api::ToolName::plain("list_commands"),
        ToolCallSource::CodeMode {
            cell_id: "cell-1".to_string(),
            runtime_tool_call_id: "tool-1".to_string(),
        },
        ToolPayload::Function {
            arguments: r#"{}"#.to_string(),
        },
    )
    .await?;

    let bundle = single_bundle_dir(temp.path())?;
    assert_single_dispatch_pair(&bundle, "direct-call")?;
    assert_single_dispatch_pair(&bundle, "code-mode-call")?;
    let replayed = rollout_trace::replay_bundle(&bundle)?;
    assert_eq!(
        replayed.tool_calls["direct-call"].model_visible_call_id,
        Some("direct-call".to_string()),
    );
    assert_eq!(
        replayed.tool_calls["direct-call"].requester,
        ToolCallRequester::Model,
    );
    assert!(
        replayed.tool_calls["direct-call"]
            .raw_invocation_payload_id
            .is_some(),
        "dispatch tracing should keep the tool invocation payload",
    );
    assert!(
        replayed.tool_calls["direct-call"]
            .raw_result_payload_id
            .is_some(),
        "direct calls should keep the model-facing result payload",
    );
    assert_eq!(
        replayed.tool_calls["code-mode-call"].model_visible_call_id,
        None,
    );
    assert_eq!(
        replayed.tool_calls["code-mode-call"].code_mode_runtime_tool_id,
        Some("tool-1".to_string()),
    );
    assert_eq!(
        replayed.tool_calls["code-mode-call"].requester,
        ToolCallRequester::CodeCell {
            code_cell_id: "code_cell:call-code".to_string(),
        },
    );
    assert!(
        replayed.tool_calls["code-mode-call"]
            .raw_result_payload_id
            .is_some(),
        "code-mode calls should keep the result returned to JavaScript",
    );

    Ok(())
}

fn install_real_tools(session: &mut Session, _turn: &TurnContext) {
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

#[tokio::test]
async fn bound_dispatch_trace_keeps_execution_owner_and_original_cell_on_success_and_failure() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let (mut session, mut origin) = make_session_and_context().await;
    install_real_tools(&mut session, &origin);
    attach_test_trace(&mut session, &origin, temp.path())?;
    session.services.rollout_thread_trace.start_code_cell_trace(
        &origin.sub_id, "origin-cell", "origin-call", "text(1)",
    );
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    origin.session = Arc::downgrade(&session);
    let origin = Arc::new(origin);
    let _ = origin.self_weak.set(Arc::downgrade(&origin));
    let owner = session.new_default_turn_with_sub_id("distinct-execution".into()).await;
    session.services.rollout_thread_trace.record_codex_turn_event(
        &owner.sub_id,
        &protocol::protocol::EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
            turn_id: owner.sub_id.clone(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: protocol::config_types::ModeKind::Default,
        }),
    );
    for (call_id, tool_name, success) in [
        ("bound-success", "list_commands", true),
        ("bound-failure", "missing_tool", false),
    ] {
        let bound = crate::bound_tool_execution::BoundTurnCapabilities::new(
            origin.clone(), owner.clone(), tokio_util::sync::CancellationToken::new(),
        );
        let result = crate::session::turn::dispatch_bound_tool_call(
            session.services.tool_service.clone(), session.clone(), origin.clone(),
            crate::session::tests::test_tool_inputs(session.clone(), origin.clone()),
            Arc::new(tokio::sync::Mutex::new(thread_service_api::TurnDiffTracker::new())),
            tool_service_api::ToolCall {
                call_id: call_id.into(), tool_name: tool_service_api::ToolName::plain(tool_name),
                payload: ToolPayload::Function { arguments: r#"{}"#.into() },
            },
            call_id.into(),
            ToolCallSource::CodeMode { cell_id: "origin-cell".into(), runtime_tool_call_id: call_id.into() },
            model_service_api::unavailable_model_attempt_context(),
            tokio_util::sync::CancellationToken::new(), bound,
        ).await;
        assert_eq!(result.is_ok(), success);
    }
    let bundle = single_bundle_dir(temp.path())?;
    assert_single_dispatch_pair(&bundle, "bound-success")?;
    assert_single_dispatch_pair(&bundle, "bound-failure")?;
    let replayed = rollout_trace::replay_bundle(&bundle)?;
    assert_eq!(replayed.tool_calls.len(), 2);
    for (id, status) in [("bound-success", ExecutionStatus::Completed), ("bound-failure", ExecutionStatus::Failed)] {
        let call = &replayed.tool_calls[id];
        assert_eq!(call.execution.status, status);
        assert_eq!(call.started_by_codex_turn_id.as_deref(), Some("distinct-execution"));
        assert_eq!(call.requester, ToolCallRequester::CodeCell { code_cell_id: "code_cell:origin-call".into() });
        assert!(call.raw_result_payload_id.is_some());
    }
    let origin_starts = fs::read_to_string(bundle.join("trace.jsonl"))?.lines()
        .map(serde_json::from_str::<rollout_trace::RawTraceEvent>)
        .collect::<Result<Vec<_>, _>>()?;
    assert!(origin_starts.iter().any(|event|
        event.codex_turn_id.as_deref() == Some(origin.sub_id.as_str()) &&
        matches!(&event.payload, rollout_trace::RawTraceEventPayload::CodeCellStarted {
            runtime_cell_id, model_visible_call_id, ..
        } if runtime_cell_id == "origin-cell" && model_visible_call_id == "origin-call")
    ));
    Ok(())
}

#[tokio::test]
async fn finish_turn_dispatch_is_traced_once_as_success_without_changing_outcome() -> anyhow::Result<()> {
    use tool_service_api::*;
    struct FinishService(std::sync::atomic::AtomicUsize);
    impl ToolServiceApi for FinishService {
        fn model_visible_specs(&self, _: ToolSpecRequest<'_>) -> Vec<ToolSpec> { unreachable!() }
        fn create_diff_consumer(&self, _: ToolDiffConsumerRequest<'_>) -> Option<Box<dyn ErasedToolArgumentDiffConsumer>> { unreachable!() }
        fn tool_supports_parallel(&self, _: ToolParallelRequest<'_>) -> bool { false }
        fn tool_is_terminal_control(&self, _: ToolParallelRequest<'_>) -> bool { true }
        fn dispatch_tool(&self, _: ToolDispatchRequest<'_>) -> ToolServiceFuture<'_, Result<ToolCallOutcome, FunctionCallError>> {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::pin(async { Ok(ToolCallOutcome::FinishTurn) })
        }
    }
    let temp = TempDir::new()?;
    let (mut session, mut turn) = make_session_and_context().await;
    attach_test_trace(&mut session, &turn, temp.path())?;
    let service = Arc::new(FinishService(std::sync::atomic::AtomicUsize::new(0)));
    session.services.tool_service = service.clone();
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    turn.session = Arc::downgrade(&session);
    let turn = Arc::new(turn);
    let _ = turn.self_weak.set(Arc::downgrade(&turn));
    let outcome = crate::session::turn::dispatch_tool_call(
        session.services.tool_service.clone(), session.clone(), turn.clone(),
        crate::session::tests::test_tool_inputs(session.clone(), turn.clone()),
        Arc::new(tokio::sync::Mutex::new(thread_service_api::TurnDiffTracker::new())),
        ToolCall { call_id: "finish".into(), tool_name: ToolName::plain("finish_probe"),
            payload: ToolPayload::Function { arguments: "{}".into() } },
        "finish-display".into(), ToolCallSource::Direct,
        model_service_api::unavailable_model_attempt_context(), tokio_util::sync::CancellationToken::new(),
    ).await?;
    assert!(matches!(outcome, ToolCallOutcome::FinishTurn));
    assert_eq!(service.0.load(std::sync::atomic::Ordering::SeqCst), 1);
    let bundle = single_bundle_dir(temp.path())?;
    assert_single_dispatch_pair(&bundle, "finish")?;
    let replayed = rollout_trace::replay_bundle(bundle)?;
    assert_eq!(replayed.tool_calls.len(), 1);
    assert_eq!(replayed.tool_calls["finish"].execution.status, ExecutionStatus::Completed);
    assert!(replayed.tool_calls["finish"].raw_result_payload_id.is_some());
    Ok(())
}

#[tokio::test]
async fn dispatch_lifecycle_trace_records_unsupported_tool_failures() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let (mut session, turn) = make_session_and_context().await;
    install_real_tools(&mut session, &turn);
    attach_test_trace(&mut session, &turn, temp.path())?;

    let session = Arc::new(session);
    let turn = Arc::new(turn);
    let result = dispatch_tool_via_tool_service(
        session,
        turn,
        "unsupported-call",
        tool_service_api::ToolName::plain("missing_tool"),
        ToolCallSource::Direct,
        ToolPayload::Function {
            arguments: "{}".to_string(),
        },
    )
    .await;

    // Unknown tool names are returned to the model so the turn can continue,
    // rather than failing the whole turn.
    assert!(matches!(result, Err(FunctionCallError::RespondToModel(ref message))
        if message.contains("unknown tool `missing_tool`")));
    let replayed = rollout_trace::replay_bundle(single_bundle_dir(temp.path())?)?;
    let tool_call = &replayed.tool_calls["unsupported-call"];
    assert_eq!(tool_call.execution.status, ExecutionStatus::Failed);
    assert!(tool_call.raw_result_payload_id.is_some());

    Ok(())
}

#[tokio::test]
async fn dispatch_lifecycle_trace_records_incompatible_payload_failures() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let (mut session, turn) = make_session_and_context().await;
    install_real_tools(&mut session, &turn);
    attach_test_trace(&mut session, &turn, temp.path())?;

    let session = Arc::new(session);
    let turn = Arc::new(turn);
    let result = dispatch_tool_via_tool_service(
        session,
        turn,
        "incompatible-call",
        tool_service_api::ToolName::plain("list_commands"),
        ToolCallSource::Direct,
        ToolPayload::Custom {
            input: "{}".to_string(),
        },
    )
    .await;

    assert!(matches!(result, Err(FunctionCallError::Fatal(_))));
    let replayed = rollout_trace::replay_bundle(single_bundle_dir(temp.path())?)?;
    let tool_call = &replayed.tool_calls["incompatible-call"];
    assert_eq!(tool_call.execution.status, ExecutionStatus::Failed);
    assert!(tool_call.raw_result_payload_id.is_some());

    Ok(())
}

#[tokio::test]
async fn direct_tool_without_code_cell_traces_only_the_tool_call() -> anyhow::Result<()> {
    let temp = TempDir::new()?;
    let (mut session, mut turn) = make_session_and_context().await;
    install_real_tools(&mut session, &turn);
    attach_test_trace(&mut session, &turn, temp.path())?;

    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    turn.session = Arc::downgrade(&session);
    let turn = Arc::new(turn);
    let _ = turn.self_weak.set(Arc::downgrade(&turn));
    dispatch_tool_via_tool_service(
        session,
        turn,
        "goal-call",
        tool_service_api::ToolName::plain("list_commands"),
        ToolCallSource::Direct,
        ToolPayload::Function {
            arguments: r#"{}"#.to_string(),
        },
    )
    .await?;

    let replayed = rollout_trace::replay_bundle(single_bundle_dir(temp.path())?)?;
    assert_eq!(replayed.code_cells.len(), 0);
    assert!(
        replayed.tool_calls["goal-call"]
            .raw_result_payload_id
            .is_some()
    );

    Ok(())
}

fn attach_test_trace(session: &mut Session, turn: &TurnContext, root: &Path) -> anyhow::Result<()> {
    let thread_id = session.conversation_id;
    let rollout_thread_trace = rollout_trace::ThreadTraceContext::start_root_in_root_for_test(
        root,
        ThreadStartedTraceMetadata {
            thread_id: thread_id.to_string(),
            agent_path: "/root".to_string(),
            task_name: None,
            nickname: None,
            agent_role: None,
            session_source: SessionSource::Exec,
            cwd: PathBuf::from("/workspace"),
            rollout_path: None,
            model: "gpt-test".to_string(),
            provider_name: "test-provider".to_string(),
            approval_policy: "never".to_string(),
            sandbox_policy: "danger-full-access".to_string(),
        },
    )?;
    rollout_thread_trace.record_codex_turn_event(
        turn.sub_id.as_str(),
        &protocol::protocol::EventMsg::TurnStarted(protocol::protocol::TurnStartedEvent {
            turn_id: turn.sub_id.clone(),
            started_at: None,
            model_context_window: None,
            collaboration_mode_kind: protocol::config_types::ModeKind::Default,
        }),
    );
    session.services.rollout_thread_trace = rollout_thread_trace;
    Ok(())
}

fn single_bundle_dir(root: &Path) -> anyhow::Result<PathBuf> {
    let mut entries = fs::read_dir(root)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    assert_eq!(entries.len(), 1);
    Ok(entries.remove(0))
}

fn assert_single_dispatch_pair(bundle: &Path, id: &str) -> anyhow::Result<()> {
    let mut starts = 0;
    let mut ends = 0;
    for line in fs::read_to_string(bundle.join("trace.jsonl"))?.lines() {
        let event: rollout_trace::RawTraceEvent = serde_json::from_str(line)?;
        match event.payload {
            rollout_trace::RawTraceEventPayload::ToolCallStarted { tool_call_id, .. } if tool_call_id == id => starts += 1,
            rollout_trace::RawTraceEventPayload::ToolCallEnded { tool_call_id, .. } if tool_call_id == id => ends += 1,
            _ => {}
        }
    }
    assert_eq!((starts, ends), (1, 1), "one actual dispatch must have one trace pair: {id}");
    Ok(())
}
