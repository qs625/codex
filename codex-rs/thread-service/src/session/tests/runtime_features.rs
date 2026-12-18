use thread_store_api::LiveThreadHandle;
use thread_store_api::SharedLiveThread;
use thread_store_api::ThreadStoreFuture;
use thread_store_api::ThreadStoreResult;

struct BlockingRunConfigLiveThread {
    inner: SharedLiveThread,
    append_started: Arc<Semaphore>,
    append_release: Arc<Semaphore>,
    fail_append: bool,
}

impl LiveThreadHandle for BlockingRunConfigLiveThread {
    fn append_items<'a>(
        &'a self,
        items: &'a [RolloutItem],
    ) -> ThreadStoreFuture<'a, ThreadStoreResult<()>> {
        Box::pin(async move {
            if items.iter().any(|item| {
                matches!(
                    item,
                    RolloutItem::EventMsg(EventMsg::ThreadRunConfigUpdated(_))
                )
            }) {
                self.append_started.add_permits(1);
                self.append_release
                    .acquire()
                    .await
                    .expect("append release semaphore should remain open")
                    .forget();
                if self.fail_append {
                    return Err(thread_store_api::ThreadStoreError::Internal {
                        message: "injected run config append failure".to_string(),
                    });
                }
            }
            self.inner.append_items(items).await
        })
    }

    fn persist(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.persist()
    }

    fn flush(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.flush()
    }

    fn shutdown(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.shutdown()
    }

    fn discard(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.discard()
    }

    fn load_history(
        &self,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThreadHistory>> {
        self.inner.load_history(include_archived)
    }

    fn read_thread(
        &self,
        include_archived: bool,
        include_history: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThread>> {
        self.inner.read_thread(include_archived, include_history)
    }

    fn update_memory_mode(
        &self,
        mode: ThreadMemoryMode,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<()>> {
        self.inner.update_memory_mode(mode, include_archived)
    }

    fn update_metadata(
        &self,
        patch: thread_store_api::ThreadMetadataPatch,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::StoredThread>> {
        self.inner.update_metadata(patch, include_archived)
    }

    fn set_title_if_absent(
        &self,
        title: String,
        include_archived: bool,
    ) -> ThreadStoreFuture<'_, ThreadStoreResult<thread_store_api::ThreadTitleUpdate>> {
        self.inner.set_title_if_absent(title, include_archived)
    }

    fn local_rollout_path(&self) -> ThreadStoreFuture<'_, ThreadStoreResult<Option<PathBuf>>> {
        self.inner.local_rollout_path()
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[serial_test::serial(host_mcp_env)]
async fn fork_startup_context_then_first_turn_diff_snapshot() -> anyhow::Result<()> {
    let server = start_mock_server().await;
    // Drop host-injected MCP endpoints so the request layout matches the
    // clean-machine snapshot instead of carrying this machine's MCP servers.
    let _host_mcp_env = crate::test_support::HostMcpEnvGuard::clear();
    mount_sse_once(
        &server,
        sse(vec![ev_response_created("resp-1"), ev_completed("resp-1")]),
    )
    .await;
    let first_forked_request = mount_sse_once(
        &server,
        sse(vec![ev_response_created("resp-2"), ev_completed("resp-2")]),
    )
    .await;

    let mut builder = test_codex().with_config(|config| {
        config.permissions.approval_policy =
            config_service::Constrained::allow_any(AskForApproval::OnRequest);
    });
    let initial = builder.build(&server).await?;
    let rollout_path = initial
        .session_configured
        .rollout_path
        .clone()
        .expect("rollout path");

    initial
        .codex
        .submit(Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "fork seed".into(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        })
        .await?;
    wait_for_event(&initial.codex, |ev| matches!(ev, EventMsg::TurnComplete(_))).await;
    // Forking reads the persisted rollout JSONL, so force the completed source turn to disk
    // before snapshotting from it.
    initial.codex.ensure_rollout_materialized().await;
    initial
        .codex
        .flush_rollout()
        .await
        .expect("source rollout should flush before fork");

    let mut fork_config = initial.config.clone();
    fork_config.permissions.approval_policy =
        config_service::Constrained::allow_any(AskForApproval::UnlessTrusted);
    // A fresh fork with the source cwd would derive the same canonical root
    // agent path as the still-live source thread, and `62214ff809` now rejects
    // that as a duplicate path claim. Fork tests give the fork its own cwd.
    let fork_cwd_dir = tempfile::tempdir()?;
    fork_config.cwd = fork_cwd_dir.path().abs();
    let forked = initial
        .thread_service
        .fork_thread(
            usize::MAX,
            fork_config.clone(),
            rollout_path,
            /*thread_source*/ None,
            /*persist_extended_history*/ false,
            /*parent_trace*/ None,
        )
        .await?;

    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Plan,
        settings: Settings {
            model: forked.session_configured.model.clone(),
            reasoning_effort: None,
            developer_instructions: Some("Fork turn collaboration instructions.".to_string()),
        },
    };
    forked
        .thread
        .submit(Op::OverrideTurnContext {
            cwd: None,
            approval_policy: Some(AskForApproval::Never),
            approvals_reviewer: None,
            sandbox_policy: None,
            permission_profile: None,
            windows_sandbox_level: None,
            model: None,
            effort: None,
            summary: None,
            service_tier: None,
            collaboration_mode: Some(collaboration_mode),
            personality: None,
        })
        .await?;

    forked
        .thread
        .submit(Op::UserInput {
            environments: None,
            items: vec![UserInput::Text {
                text: "after fork".into(),
                text_elements: Vec::new(),
            }],
            final_output_json_schema: None,
            responsesapi_client_metadata: None,
        })
        .await?;
    wait_for_event(&forked.thread, |ev| matches!(ev, EventMsg::TurnComplete(_))).await;

    let request = first_forked_request.single_request();
    let snapshot = context_snapshot::format_labeled_requests_snapshot(
        "First request after fork when startup preserves the parent baseline, the fork changes approval policy, and the first forked turn enters plan mode.",
        &[("First Forked Turn Request", &request)],
        &ContextSnapshotOptions::default()
            .render_mode(ContextSnapshotRenderMode::KindWithTextPrefix { max_chars: 96 })
            .strip_capability_instructions()
            .strip_agents_md_user_context(),
    );

    let mut settings = insta::Settings::clone_current();
    settings.set_snapshot_path("snapshots");
    settings.set_prepend_module_to_snapshot(false);
    settings.bind(|| {
        insta::assert_snapshot!(
            "codex_core__codex_tests__fork_startup_context_then_first_turn_diff",
            snapshot
        );
    });

    Ok(())
}

#[tokio::test]
async fn record_initial_history_forked_hydrates_previous_turn_settings() {
    let (session, turn_context) = make_session_and_context().await;
    let previous_model = "forked-rollout-model";
    let previous_context_item = TurnContextItem {
        turn_id: Some(turn_context.sub_id.clone()),
        trace_id: turn_context.trace_id.clone(),
        #[allow(deprecated)]
        cwd: turn_context.cwd.to_path_buf(),
        current_date: turn_context.current_date.clone(),
        timezone: turn_context.timezone.clone(),
        approval_policy: turn_context.approval_policy.value(),
        sandbox_policy: turn_context.sandbox_policy(),
        permission_profile: None,
        network: None,
        file_system_sandbox_policy: None,
        model: previous_model.to_string(),
        personality: turn_context.personality,
        collaboration_mode: Some(turn_context.collaboration_mode.clone()),
        effort: turn_context.reasoning_effort,
        summary: turn_context.reasoning_summary,
        user_instructions: None,
        developer_instructions: None,
        init_context_snapshot: None,
        final_output_json_schema: None,
        truncation_policy: Some(turn_context.truncation_policy),
    };
    let turn_id = previous_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let rollout_items = vec![
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "forked seed".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )),
        RolloutItem::TurnContext(previous_context_item.clone()),
        RolloutItem::EventMsg(EventMsg::TurnComplete(
            protocol::protocol::TurnCompleteEvent {
                turn_id,
                last_agent_message: None,
                completed_at: None,
                duration_ms: None,
                time_to_first_token_ms: None,
            },
        )),
    ];

    session
        .record_initial_history(InitialHistory::Forked(rollout_items))
        .await;

    let history = session.clone_history().await;
    assert_eq!(
        session.previous_turn_settings().await,
        Some(PreviousTurnSettings {
            model: previous_model.to_string(),
        })
    );
    assert_eq!(history.raw_items(), &[]);
    assert_eq!(
        serde_json::to_value(session.reference_context_item().await)
            .expect("serialize fork reference context item"),
        serde_json::to_value(Some(previous_context_item))
            .expect("serialize expected reference context item")
    );
}

#[tokio::test]
async fn thread_rollback_drops_last_turn_from_history() {
    let (mut sess, mut tc) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    sess.tx_event = tx;
    let rollout_path = attach_thread_persistence(&mut sess).await;
    let sess = Arc::new(sess);
    let _ = sess.self_weak.set(Arc::downgrade(&sess));
    tc.session = Arc::downgrade(&sess);
    let tc = Arc::new(tc);

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    let turn_1 = vec![
        user_message("turn 1 user"),
        assistant_message("turn 1 assistant"),
    ];
    let turn_2 = vec![
        user_message("turn 2 user"),
        assistant_message("turn 2 assistant"),
    ];
    let mut full_history = Vec::new();
    full_history.extend(initial_context.clone());
    full_history.extend(turn_1.clone());
    full_history.extend(turn_2);
    sess.replace_history_for_test(full_history.clone(), Some(tc.to_turn_context_item()))
        .await;
    let rollout_items: Vec<RolloutItem> = full_history
        .into_iter()
        .map(RolloutItem::ResponseItem)
        .collect();
    sess.persist_rollout_items(&rollout_items).await;
    sess.set_previous_turn_settings(Some(PreviousTurnSettings {
        model: "stale-model".to_string(),
    }))
    .await;
    {
        let mut state = sess.state.lock().await;
        state.set_reference_context_item(Some(tc.to_turn_context_item()));
    }

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;

    let rollback_event = wait_for_thread_rolled_back(&rx).await;
    assert_eq!(rollback_event.num_turns, 1);

    let mut expected = Vec::new();
    expected.extend(initial_context);
    expected.extend(turn_1);

    let history = sess.clone_history().await;
    assert_eq!(expected, history.raw_items());
    assert_eq!(sess.previous_turn_settings().await, None);
    assert!(sess.reference_context_item().await.is_none());

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    assert!(resumed.history.iter().any(|item| {
        matches!(
            item,
            RolloutItem::EventMsg(EventMsg::ThreadRolledBack(rollback))
            if rollback.num_turns == 1
        )
    }));
}

#[tokio::test]
async fn thread_rollback_clears_history_when_num_turns_exceeds_existing_turns() {
    let (mut sess, mut tc) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    sess.tx_event = tx;
    attach_thread_persistence(&mut sess).await;
    let sess = Arc::new(sess);
    let _ = sess.self_weak.set(Arc::downgrade(&sess));
    tc.session = Arc::downgrade(&sess);
    let tc = Arc::new(tc);

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    let turn_1 = vec![user_message("turn 1 user")];
    let mut full_history = Vec::new();
    full_history.extend(initial_context.clone());
    full_history.extend(turn_1);
    sess.replace_history_for_test(full_history.clone(), Some(tc.to_turn_context_item()))
        .await;
    let rollout_items: Vec<RolloutItem> = full_history
        .into_iter()
        .map(RolloutItem::ResponseItem)
        .collect();
    sess.persist_rollout_items(&rollout_items).await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 99).await;

    let rollback_event = wait_for_thread_rolled_back(&rx).await;
    assert_eq!(rollback_event.num_turns, 99);

    let history = sess.clone_history().await;
    assert_eq!(initial_context, history.raw_items());
}

#[tokio::test]
async fn thread_rollback_fails_without_persisted_thread_history() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    sess.record_into_history(&initial_context, tc.as_ref())
        .await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;

    let error_event = wait_for_thread_rollback_failed(&rx).await;
    assert_eq!(
        error_event.message,
        "thread rollback requires persisted thread history"
    );
    assert_eq!(
        error_event.codex_error_info,
        Some(ErrorInfo::ThreadRollbackFailed)
    );
    assert_eq!(sess.clone_history().await.raw_items(), initial_context);
}

#[tokio::test]
async fn thread_rollback_recomputes_previous_turn_settings_and_reference_context_from_replay() {
    let (mut sess, mut tc) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    sess.tx_event = tx;
    attach_thread_persistence(&mut sess).await;
    let sess = Arc::new(sess);
    let _ = sess.self_weak.set(Arc::downgrade(&sess));
    tc.session = Arc::downgrade(&sess);
    let tc = Arc::new(tc);

    let first_context_item = tc.to_turn_context_item();
    let first_turn_id = first_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let mut rolled_back_context_item = first_context_item.clone();
    rolled_back_context_item.turn_id = Some("rolled-back-turn".to_string());
    rolled_back_context_item.model = "rolled-back-model".to_string();
    let rolled_back_turn_id = rolled_back_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let turn_one_user = user_message("turn 1 user");
    let turn_one_assistant = assistant_message("turn 1 assistant");
    let turn_two_user = user_message("turn 2 user");
    let turn_two_assistant = assistant_message("turn 2 assistant");

    sess.persist_rollout_items(&[
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: first_turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "turn 1 user".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )),
        RolloutItem::TurnContext(first_context_item.clone()),
        RolloutItem::ResponseItem(turn_one_user.clone()),
        RolloutItem::ResponseItem(turn_one_assistant.clone()),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: first_turn_id,
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: rolled_back_turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(
            protocol::protocol::UserMessageEvent {
                message: "turn 2 user".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            },
        )),
        RolloutItem::TurnContext(rolled_back_context_item),
        RolloutItem::ResponseItem(turn_two_user),
        RolloutItem::ResponseItem(turn_two_assistant),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: rolled_back_turn_id,
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ])
    .await;
    sess.replace_history_for_test(
        vec![assistant_message("stale history")],
        Some(first_context_item.clone()),
    )
    .await;
    sess.set_previous_turn_settings(Some(PreviousTurnSettings {
        model: "stale-model".to_string(),
    }))
    .await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;
    let rollback_event = wait_for_thread_rolled_back(&rx).await;
    assert_eq!(rollback_event.num_turns, 1);

    assert_eq!(
        sess.clone_history().await.raw_items(),
        vec![turn_one_user, turn_one_assistant]
    );
    assert_eq!(
        sess.previous_turn_settings().await,
        Some(PreviousTurnSettings {
            model: tc.model_info.slug.clone(),
        })
    );
    assert_eq!(
        serde_json::to_value(sess.reference_context_item().await)
            .expect("serialize replay reference context item"),
        serde_json::to_value(Some(first_context_item))
            .expect("serialize expected reference context item")
    );
}

#[tokio::test]
async fn thread_rollback_restores_cleared_reference_context_item_after_compaction() {
    let (mut raw_sess, tc) = make_session_and_context().await;
    attach_thread_persistence(&mut raw_sess).await;
    let sess = Arc::new(raw_sess);

    let first_context_item = tc.to_turn_context_item();
    let first_turn_id = first_context_item
        .turn_id
        .clone()
        .expect("turn context should have turn_id");
    let compact_turn_id = "compact-turn".to_string();
    let rolled_back_turn_id = "rolled-back-turn".to_string();
    let compacted_history = vec![
        user_message("turn 1 user"),
        user_message("summary after compaction"),
    ];
    let expected_compacted_history = vec![assistant_message("summary after compaction")];

    sess.persist_rollout_items(&[
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: first_turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "turn 1 user".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
        RolloutItem::TurnContext(first_context_item.clone()),
        RolloutItem::ResponseItem(user_message("turn 1 user")),
        RolloutItem::ResponseItem(assistant_message("turn 1 assistant")),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: first_turn_id,
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: compact_turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::Compacted(CompactedItem {
            message: "summary after compaction".to_string(),
            replacement_history: Some(compacted_history.clone()),
            visible_replacement_history_len: None,
        }),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: compact_turn_id,
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: rolled_back_turn_id.clone(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "turn 2 user".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
        RolloutItem::TurnContext(TurnContextItem {
            turn_id: Some(rolled_back_turn_id.clone()),
            model: "rolled-back-model".to_string(),
            ..first_context_item.clone()
        }),
        RolloutItem::ResponseItem(user_message("turn 2 user")),
        RolloutItem::ResponseItem(assistant_message("turn 2 assistant")),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: rolled_back_turn_id,
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ])
    .await;
    sess.replace_history_for_test(
        vec![assistant_message("stale history")],
        Some(first_context_item),
    )
    .await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;

    assert_eq!(
        sess.clone_history().await.raw_items(),
        expected_compacted_history
    );
    assert!(sess.reference_context_item().await.is_none());
}

#[tokio::test]
async fn thread_rollback_persists_marker_and_replays_cumulatively() {
    let (mut sess, mut tc) = make_session_and_context().await;
    let (tx, rx) = async_channel::unbounded();
    sess.tx_event = tx;
    let rollout_path = attach_thread_persistence(&mut sess).await;
    let sess = Arc::new(sess);
    let _ = sess.self_weak.set(Arc::downgrade(&sess));
    tc.session = Arc::downgrade(&sess);
    let tc = Arc::new(tc);
    let turn_context_item = tc.to_turn_context_item();

    sess.persist_rollout_items(&[
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: "turn-1".to_string(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "turn 1 user".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
        RolloutItem::TurnContext(turn_context_item.clone()),
        RolloutItem::ResponseItem(user_message("turn 1 user")),
        RolloutItem::ResponseItem(assistant_message("turn 1 assistant")),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-1".to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: "turn-2".to_string(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "turn 2 user".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
        RolloutItem::TurnContext(turn_context_item.clone()),
        RolloutItem::ResponseItem(user_message("turn 2 user")),
        RolloutItem::ResponseItem(assistant_message("turn 2 assistant")),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-2".to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
        RolloutItem::EventMsg(EventMsg::TurnStarted(
            protocol::protocol::TurnStartedEvent {
                turn_id: "turn-3".to_string(),
                started_at: None,
                model_context_window: Some(128_000),
                collaboration_mode_kind: ModeKind::Default,
            },
        )),
        RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
            message: "turn 3 user".to_string(),
            images: None,
            local_images: Vec::new(),
            skills: Vec::new(),
            text_elements: Vec::new(),
        })),
        RolloutItem::TurnContext(turn_context_item),
        RolloutItem::ResponseItem(user_message("turn 3 user")),
        RolloutItem::ResponseItem(assistant_message("turn 3 assistant")),
        RolloutItem::EventMsg(EventMsg::TurnComplete(TurnCompleteEvent {
            turn_id: "turn-3".to_string(),
            last_agent_message: None,
            completed_at: None,
            duration_ms: None,
            time_to_first_token_ms: None,
        })),
    ])
    .await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;
    let first_rollback = wait_for_thread_rolled_back(&rx).await;
    assert_eq!(first_rollback.num_turns, 1);
    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;
    let second_rollback = wait_for_thread_rolled_back(&rx).await;
    assert_eq!(second_rollback.num_turns, 1);

    assert_eq!(
        sess.clone_history().await.raw_items(),
        vec![
            user_message("turn 1 user"),
            assistant_message("turn 1 assistant")
        ]
    );

    let InitialHistory::Resumed(resumed) = RolloutRecorder::get_rollout_history(&rollout_path)
        .await
        .expect("read rollout history")
    else {
        panic!("expected resumed rollout history");
    };
    let rollback_markers = resumed
        .history
        .iter()
        .filter(|item| matches!(item, RolloutItem::EventMsg(EventMsg::ThreadRolledBack(_))))
        .count();
    assert_eq!(rollback_markers, 2);
}

#[tokio::test]
async fn thread_rollback_fails_when_turn_in_progress() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    sess.record_into_history(&initial_context, tc.as_ref())
        .await;

    *sess.active_turn.lock().await = Some(crate::state::ActiveTurn::default());
    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 1).await;

    let error_event = wait_for_thread_rollback_failed(&rx).await;
    assert_eq!(
        error_event.codex_error_info,
        Some(ErrorInfo::ThreadRollbackFailed)
    );

    let history = sess.clone_history().await;
    assert_eq!(initial_context, history.raw_items());
}

#[tokio::test]
async fn thread_rollback_fails_when_num_turns_is_zero() {
    let (sess, tc, rx) = make_session_and_context_with_rx().await;

    let initial_context = sess.build_initial_context(tc.as_ref()).await;
    sess.record_into_history(&initial_context, tc.as_ref())
        .await;

    handlers::thread_rollback(&sess, "sub-1".to_string(), /*num_turns*/ 0).await;

    let error_event = wait_for_thread_rollback_failed(&rx).await;
    assert_eq!(error_event.message, "num_turns must be >= 1");
    assert_eq!(
        error_event.codex_error_info,
        Some(ErrorInfo::ThreadRollbackFailed)
    );

    let history = sess.clone_history().await;
    assert_eq!(initial_context, history.raw_items());
}

#[tokio::test]
async fn set_rate_limits_retains_previous_credits() {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let config = build_test_config(codex_home.path()).await;
    let config = Arc::new(config);
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let reasoning_effort = config.model_reasoning_effort.clone();
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort,
            developer_instructions: None,
        },
    };
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: Vec::new(),
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };

    let mut state = SessionState::new(session_configuration);
    let initial = RateLimitSnapshot {
        limit_id: None,
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 10.0,
            window_minutes: Some(15),
            resets_at: Some(1_700),
        }),
        secondary: None,
        credits: Some(CreditsSnapshot {
            has_credits: true,
            unlimited: false,
            balance: Some("10.00".to_string()),
        }),
        plan_type: Some(protocol::account::PlanType::Plus),
        rate_limit_reached_type: None,
    };
    state.set_rate_limits(initial.clone());

    let update = RateLimitSnapshot {
        limit_id: Some("codex_other".to_string()),
        limit_name: Some("codex_other".to_string()),
        primary: Some(RateLimitWindow {
            used_percent: 40.0,
            window_minutes: Some(30),
            resets_at: Some(1_800),
        }),
        secondary: Some(RateLimitWindow {
            used_percent: 5.0,
            window_minutes: Some(60),
            resets_at: Some(1_900),
        }),
        credits: None,
        plan_type: None,
        rate_limit_reached_type: None,
    };
    state.set_rate_limits(update.clone());

    assert_eq!(
        state.latest_rate_limits,
        Some(RateLimitSnapshot {
            limit_id: Some("codex_other".to_string()),
            limit_name: Some("codex_other".to_string()),
            primary: update.primary.clone(),
            secondary: update.secondary,
            credits: initial.credits,
            plan_type: initial.plan_type,
            rate_limit_reached_type: None,
        })
    );
}

#[tokio::test]
async fn set_rate_limits_updates_plan_type_when_present() {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let config = build_test_config(codex_home.path()).await;
    let config = Arc::new(config);
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let reasoning_effort = config.model_reasoning_effort.clone();
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort,
            developer_instructions: None,
        },
    };
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: Vec::new(),
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };

    let mut state = SessionState::new(session_configuration);
    let initial = RateLimitSnapshot {
        limit_id: None,
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 15.0,
            window_minutes: Some(20),
            resets_at: Some(1_600),
        }),
        secondary: Some(RateLimitWindow {
            used_percent: 5.0,
            window_minutes: Some(45),
            resets_at: Some(1_650),
        }),
        credits: Some(CreditsSnapshot {
            has_credits: true,
            unlimited: false,
            balance: Some("15.00".to_string()),
        }),
        plan_type: Some(protocol::account::PlanType::Plus),
        rate_limit_reached_type: None,
    };
    state.set_rate_limits(initial.clone());

    let update = RateLimitSnapshot {
        limit_id: None,
        limit_name: None,
        primary: Some(RateLimitWindow {
            used_percent: 35.0,
            window_minutes: Some(25),
            resets_at: Some(1_700),
        }),
        secondary: None,
        credits: None,
        plan_type: Some(protocol::account::PlanType::Pro),
        rate_limit_reached_type: None,
    };
    state.set_rate_limits(update.clone());

    assert_eq!(
        state.latest_rate_limits,
        Some(RateLimitSnapshot {
            limit_id: Some("codex".to_string()),
            limit_name: None,
            primary: update.primary,
            secondary: update.secondary,
            credits: initial.credits,
            plan_type: update.plan_type,
            rate_limit_reached_type: None,
        })
    );
}

#[test]
fn prefers_structured_content_when_present() {
    let ctr = McpCallToolResult {
        // Content present but should be ignored because structured_content is set.
        content: vec![text_block("ignored")],
        is_error: None,
        structured_content: Some(json!({
            "ok": true,
            "value": 42
        })),
        meta: None,
    };

    let got = ctr.into_function_call_output_payload();
    let expected = FunctionCallOutputPayload {
        body: FunctionCallOutputBody::Text(
            serde_json::to_string(&json!({
                "ok": true,
                "value": 42
            }))
            .unwrap(),
        ),
        success: Some(true),
    };

    assert_eq!(expected, got);
}

#[tokio::test]
async fn includes_timed_out_message() {
    let exec = ExecToolCallOutput {
        exit_code: 0,
        stdout: StreamOutput::new(String::new()),
        stderr: StreamOutput::new(String::new()),
        aggregated_output: StreamOutput::new("Command output".to_string()),
        duration: StdDuration::from_secs(1),
        timed_out: true,
    };
    let (_, turn_context) = make_session_and_context().await;

    let out = format_exec_output_str(&exec, turn_context.truncation_policy);

    assert_eq!(
        out,
        "command timed out after 1000 milliseconds\nCommand output"
    );
}

#[tokio::test]
async fn turn_context_with_model_updates_model_fields() {
    let (session, mut turn_context) = make_session_and_context().await;
    turn_context.reasoning_effort = Some(ReasoningEffortConfig::MINIMAL);
    let updated = turn_context
        .with_model("gpt-5.4".to_string(), &session.services.model_service)
        .await;
    let expected_model_info = session
        .services
        .model_service
        .get_model_info("gpt-5.4")
        .await
        .expect("model info");

    assert_eq!(updated.config.model.as_deref(), Some("gpt-5.4"));
    assert_eq!(updated.collaboration_mode.model(), "gpt-5.4");
    assert_eq!(updated.model_info, expected_model_info);
    assert_eq!(
        updated.reasoning_effort,
        Some(ReasoningEffortConfig::MEDIUM)
    );
    assert_eq!(
        updated.collaboration_mode.reasoning_effort(),
        Some(ReasoningEffortConfig::MEDIUM)
    );
    assert_eq!(
        updated.config.model_reasoning_effort,
        Some(ReasoningEffortConfig::MEDIUM)
    );
    assert_eq!(
        updated.truncation_policy,
        expected_model_info.truncation_policy.into()
    );
}

#[tokio::test]
async fn agent_shared_config_inherits_effective_model_provider_binding() {
    let (_, mut turn_context) = make_session_and_context().await;
    let mut effective_config = (*turn_context.config).clone();
    let provider = ModelProviderInfo {
        name: "DeepSeek".to_string(),
        base_url: Some("https://api.deepseek.example/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    effective_config
        .model_providers
        .insert("deepseek".to_string(), provider.clone());
    effective_config.model_provider_id = "deepseek".to_string();
    effective_config.model_provider = provider.clone();
    turn_context.config = Arc::new(effective_config);
    turn_context.model_info.slug = "deepseek-flash".to_string();

    let inherited = turn_context
        .build_agent_shared_config(/*cwd*/ None)
        .expect("agent config should inherit");

    assert_eq!(inherited.model.as_deref(), Some("deepseek-flash"));
    assert_eq!(inherited.model_provider_id, "deepseek");
    assert_eq!(inherited.model_provider, provider);
}

#[test]
fn falls_back_to_content_when_structured_is_null() {
    let ctr = McpCallToolResult {
        content: vec![text_block("hello"), text_block("world")],
        is_error: None,
        structured_content: Some(serde_json::Value::Null),
        meta: None,
    };

    let got = ctr.into_function_call_output_payload();
    let expected = FunctionCallOutputPayload {
        body: FunctionCallOutputBody::Text(
            serde_json::to_string(&vec![text_block("hello"), text_block("world")]).unwrap(),
        ),
        success: Some(true),
    };

    assert_eq!(expected, got);
}

#[test]
fn success_flag_reflects_is_error_true() {
    let ctr = McpCallToolResult {
        content: vec![text_block("unused")],
        is_error: Some(true),
        structured_content: Some(json!({ "message": "bad" })),
        meta: None,
    };

    let got = ctr.into_function_call_output_payload();
    let expected = FunctionCallOutputPayload {
        body: FunctionCallOutputBody::Text(
            serde_json::to_string(&json!({ "message": "bad" })).unwrap(),
        ),
        success: Some(false),
    };

    assert_eq!(expected, got);
}

#[test]
fn success_flag_true_with_no_error_and_content_used() {
    let ctr = McpCallToolResult {
        content: vec![text_block("alpha")],
        is_error: Some(false),
        structured_content: None,
        meta: None,
    };

    let got = ctr.into_function_call_output_payload();
    let expected = FunctionCallOutputPayload {
        body: FunctionCallOutputBody::Text(
            serde_json::to_string(&vec![text_block("alpha")]).unwrap(),
        ),
        success: Some(true),
    };

    assert_eq!(expected, got);
}

async fn wait_for_thread_rolled_back(rx: &async_channel::Receiver<Event>) -> ThreadRolledBackEvent {
    let deadline = StdDuration::from_secs(2);
    let start = std::time::Instant::now();
    loop {
        let remaining = deadline.saturating_sub(start.elapsed());
        let evt = tokio::time::timeout(remaining, rx.recv())
            .await
            .expect("timeout waiting for event")
            .expect("event");
        match evt.msg {
            EventMsg::ThreadRolledBack(payload) => return payload,
            _ => continue,
        }
    }
}

async fn wait_for_thread_rollback_failed(rx: &async_channel::Receiver<Event>) -> ErrorEvent {
    let deadline = StdDuration::from_secs(2);
    let start = std::time::Instant::now();
    loop {
        let remaining = deadline.saturating_sub(start.elapsed());
        let evt = tokio::time::timeout(remaining, rx.recv())
            .await
            .expect("timeout waiting for event")
            .expect("event");
        match evt.msg {
            EventMsg::Error(payload)
                if payload.codex_error_info == Some(ErrorInfo::ThreadRollbackFailed) =>
            {
                return payload;
            }
            _ => continue,
        }
    }
}

pub(crate) async fn attach_thread_persistence(session: &mut Session) -> PathBuf {
    let config = session.get_config().await;
    let live_thread = LiveThread::create(
        Arc::clone(&session.services.thread_store),
        CreateThreadParams {
            thread_id: session.conversation_id,
            forked_from_id: None,
            source: SessionSource::Exec,
            thread_source: None,
            base_instructions: BaseInstructions::default(),
            dynamic_tools: Vec::new(),
            metadata: ThreadPersistenceMetadata {
                cwd: Some(config.cwd.to_path_buf()),
                model_provider: config.model_provider_id.clone(),
                memory_mode: if config.memories.generate_memories {
                    ThreadMemoryMode::Enabled
                } else {
                    ThreadMemoryMode::Disabled
                },
                root_agent_role: None,
                root_agent_role_description: None,
                root_agent_role_instructions: None,
                root_agent_path: None,
                root_thread_mode: None,
            },
            event_persistence_mode: ThreadEventPersistenceMode::Limited,
        },
    )
    .await
    .expect("create thread persistence");
    session.services.live_thread = Some(Arc::new(live_thread));
    session.ensure_rollout_materialized().await;
    session
        .flush_rollout()
        .await
        .expect("attached rollout should flush");
    session
        .current_rollout_path()
        .await
        .expect("load rollout path")
        .expect("thread should have rollout path")
}

fn text_block(s: &str) -> serde_json::Value {
    json!({
        "type": "text",
        "text": s,
    })
}

async fn build_test_config(codex_home: &Path) -> Config {
    ConfigBuilder::without_managed_config_for_tests()
        .codex_home(codex_home.to_path_buf())
        .fallback_cwd(Some(codex_home.to_path_buf()))
        .build()
        .await
        .expect("load default test config")
}

fn session_telemetry(
    conversation_id: ThreadId,
    config: &Config,
    model_info: &ModelInfo,
    session_source: SessionSource,
) -> SessionTelemetry {
    SessionTelemetry::new(
        conversation_id,
        get_model_offline_for_tests(config.model.as_deref()).as_str(),
        model_info.slug.as_str(),
        /*account_id*/ None,
        Some("test@test.com".to_string()),
        Some(TelemetryAuthMode::Chatgpt),
        "test_originator".to_string(),
        /*log_user_prompts*/ false,
        "test".to_string(),
        session_source,
    )
}

#[tokio::test]
async fn session_settings_null_service_tier_update_clears_service_tier() {
    let session_configuration = make_session_configuration_for_tests().await;

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            service_tier: Some(None),
            ..Default::default()
        })
        .expect("null service tier update should apply");

    assert_eq!(updated.service_tier, None);
}

#[tokio::test]
async fn session_settings_model_provider_update_switches_provider() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let mut config = (*session_configuration.original_config_do_not_use).clone();
    let provider = ModelProviderInfo {
        name: "Corp".to_string(),
        base_url: Some("https://corp.example.test/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    config
        .model_providers
        .insert("corp".to_string(), provider.clone());
    session_configuration.original_config_do_not_use = Arc::new(config);

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            model_provider: Some("corp".to_string()),
            ..Default::default()
        })
        .expect("model provider update should apply");

    assert_eq!(updated.provider, provider);
    assert_eq!(updated.original_config_do_not_use.model_provider_id, "corp");
    assert_eq!(updated.original_config_do_not_use.model_provider, provider);
}

#[tokio::test]
async fn session_settings_model_update_infers_model_option_provider() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let mut config = (*session_configuration.original_config_do_not_use).clone();
    let provider = ModelProviderInfo {
        name: "ModelHub GPT".to_string(),
        base_url: Some("https://modelhub.example.test/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    config
        .model_providers
        .insert("modelhub-gpt".to_string(), provider.clone());
    config
        .model_options
        .push(config_service::config_toml::ModelOptionToml {
            model: "gpt-5.5-2026-04-24".to_string(),
            provider: "modelhub-gpt".to_string(),
            ..Default::default()
        });
    session_configuration.original_config_do_not_use = Arc::new(config);

    let collaboration_mode = session_configuration.collaboration_mode.with_updates(
        Some("gpt-5.5-2026-04-24".to_string()),
        None,
        /*developer_instructions*/ None,
    );
    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            collaboration_mode: Some(collaboration_mode),
            ..Default::default()
        })
        .expect("model option provider should be inferred from model update");

    assert_eq!(updated.provider, provider);
    assert_eq!(
        updated.original_config_do_not_use.model_provider_id,
        "modelhub-gpt"
    );
    assert_eq!(updated.original_config_do_not_use.model_provider, provider);
}

#[tokio::test]
async fn per_turn_config_preserves_explicit_modelhub_model_and_provider() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let mut config = (*session_configuration.original_config_do_not_use).clone();
    let provider = ModelProviderInfo {
        name: "ModelHub GPT".to_string(),
        base_url: Some("https://modelhub.example.test/v1".to_string()),
        ..ModelProviderInfo::default()
    };
    config
        .model_providers
        .insert("modelhub-gpt".to_string(), provider.clone());
    session_configuration.original_config_do_not_use = Arc::new(config);

    let collaboration_mode = session_configuration.collaboration_mode.with_updates(
        Some("gpt-5.5-2026-04-24".to_string()),
        None,
        /*developer_instructions*/ None,
    );
    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            model_provider: Some("modelhub-gpt".to_string()),
            collaboration_mode: Some(collaboration_mode),
            ..Default::default()
        })
        .expect("explicit modelhub model/provider update should apply");

    let per_turn_config = Session::build_per_turn_config(&updated, updated.cwd.clone());

    assert_eq!(per_turn_config.model.as_deref(), Some("gpt-5.5-2026-04-24"));
    assert_eq!(per_turn_config.model_provider_id, "modelhub-gpt");
    assert_eq!(per_turn_config.model_provider, provider);
}

#[tokio::test]
async fn session_settings_legacy_fast_service_tier_update_uses_priority_request_value() {
    let session_configuration = make_session_configuration_for_tests().await;

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            service_tier: Some(Some("fast".to_string())),
            ..Default::default()
        })
        .expect("legacy fast service tier update should apply");

    assert_eq!(
        updated.service_tier,
        Some(ServiceTier::Fast.request_value().to_string())
    );
}

pub(crate) async fn make_session_configuration_for_tests() -> SessionConfiguration {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let config = build_test_config(codex_home.path()).await;
    let config = Arc::new(config);
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let reasoning_effort = config.model_reasoning_effort.clone();
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort,
            developer_instructions: None,
        },
    };

    SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: Vec::new(),
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    }
}

fn turn_environments_for_tests(
    environment: &Arc<dyn exec_server_api::ExecEnvironment>,
    cwd: &utils_absolute_path::AbsolutePathBuf,
) -> crate::environment_selection::ResolvedTurnEnvironments {
    crate::environment_selection::ResolvedTurnEnvironments {
        turn_environments: vec![TurnEnvironment {
            environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
            environment: Arc::clone(environment),
            cwd: cwd.clone(),
            shell: None,
        }],
    }
}

#[tokio::test]
async fn session_configuration_apply_preserves_profile_file_system_policy_on_cwd_only_update() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let workspace = tempfile::tempdir().expect("create temp dir");
    let project_root = workspace.path().join("project");
    let original_cwd = project_root.join("subdir");
    let docs_dir = original_cwd.join("docs");
    std::fs::create_dir_all(&docs_dir).expect("create docs dir");
    let docs_dir = docs_dir.abs();

    session_configuration.cwd = original_cwd.abs();
    let sandbox_policy = SandboxPolicy::WorkspaceWrite {
        writable_roots: Vec::new(),
        network_access: false,
        exclude_tmpdir_env_var: true,
        exclude_slash_tmp: true,
    };
    let file_system_sandbox_policy = FileSystemSandboxPolicy::restricted(vec![
        FileSystemSandboxEntry {
            path: FileSystemPath::Special {
                value: FileSystemSpecialPath::project_roots(/*subpath*/ None),
            },
            access: FileSystemAccessMode::Write,
        },
        FileSystemSandboxEntry {
            path: FileSystemPath::Path { path: docs_dir },
            access: FileSystemAccessMode::Read,
        },
    ]);
    let network_sandbox_policy = NetworkSandboxPolicy::from(&sandbox_policy);
    session_configuration
        .set_permission_profile_for_tests(
            PermissionProfile::from_runtime_permissions_with_enforcement(
                SandboxEnforcement::from_legacy_sandbox_policy(&sandbox_policy),
                &file_system_sandbox_policy,
                network_sandbox_policy,
            ),
        )
        .expect("set permission profile");
    let expected_file_system_sandbox_policy = file_system_sandbox_policy
        .materialize_project_roots_with_workspace_roots(&session_configuration.workspace_roots);

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            cwd: Some(project_root),
            ..Default::default()
        })
        .expect("cwd-only update should succeed");

    assert_eq!(
        updated.file_system_sandbox_policy(),
        expected_file_system_sandbox_policy
    );
}

#[tokio::test]
async fn session_configuration_apply_permission_profile_preserves_existing_deny_read_entries() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let cwd = tempfile::tempdir().expect("create temp dir");
    session_configuration.cwd = cwd.path().abs();

    let workspace_policy = SandboxPolicy::new_workspace_write_policy();
    let deny_entry = FileSystemSandboxEntry {
        path: FileSystemPath::GlobPattern {
            pattern: "**/*.env".to_string(),
        },
        access: FileSystemAccessMode::None,
    };
    let mut existing_file_system_policy =
        FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(
            &workspace_policy,
            session_configuration.cwd.as_path(),
        );
    existing_file_system_policy.glob_scan_max_depth = Some(2);
    existing_file_system_policy.entries.push(deny_entry.clone());
    session_configuration
        .set_permission_profile_for_tests(
            PermissionProfile::from_runtime_permissions_with_enforcement(
                SandboxEnforcement::from_legacy_sandbox_policy(&workspace_policy),
                &existing_file_system_policy,
                NetworkSandboxPolicy::Restricted,
            ),
        )
        .expect("set permission profile");

    let requested_file_system_policy = FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(
        &workspace_policy,
        session_configuration.cwd.as_path(),
    );
    let permission_profile = protocol::models::PermissionProfile::from_runtime_permissions(
        &requested_file_system_policy,
        NetworkSandboxPolicy::Restricted,
    );
    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            permission_profile: Some(permission_profile),
            ..Default::default()
        })
        .expect("permission profile update should succeed");

    let mut expected_file_system_policy = requested_file_system_policy
        .materialize_project_roots_with_workspace_roots(&session_configuration.workspace_roots);
    expected_file_system_policy.glob_scan_max_depth = Some(2);
    expected_file_system_policy.entries.push(deny_entry);
    assert_eq!(
        updated.file_system_sandbox_policy(),
        expected_file_system_policy
    );
}

#[tokio::test]
async fn session_configuration_apply_permission_profile_accepts_direct_write_roots() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let cwd = tempfile::tempdir().expect("create cwd");
    session_configuration.cwd = cwd.path().abs();
    let external_write_dir = tempfile::tempdir().expect("create external write root");
    let external_write_path = AbsolutePathBuf::from_absolute_path(
        utils_absolute_path::canonicalize_preserving_symlinks(external_write_dir.path())
            .expect("canonical temp dir"),
    )
    .expect("canonical temp dir should be absolute");
    let file_system_sandbox_policy =
        FileSystemSandboxPolicy::restricted(vec![FileSystemSandboxEntry {
            path: FileSystemPath::Path {
                path: external_write_path.clone(),
            },
            access: FileSystemAccessMode::Write,
        }]);
    let permission_profile = PermissionProfile::from_runtime_permissions(
        &file_system_sandbox_policy,
        NetworkSandboxPolicy::Restricted,
    );

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            permission_profile: Some(permission_profile.clone()),
            ..Default::default()
        })
        .expect("permission profile update should accept direct runtime permissions");

    assert_eq!(updated.permission_profile(), permission_profile);
    assert_eq!(
        updated.file_system_sandbox_policy(),
        file_system_sandbox_policy
    );
    assert_eq!(
        updated.sandbox_policy(),
        SandboxPolicy::WorkspaceWrite {
            writable_roots: vec![external_write_path],
            network_access: false,
            exclude_tmpdir_env_var: true,
            exclude_slash_tmp: true,
        }
    );
}

#[tokio::test]
async fn session_configuration_apply_rebinds_symbolic_profile_to_updated_workspace_roots() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let old_root = tempfile::tempdir().expect("create old root");
    let new_root = tempfile::tempdir().expect("create new root");
    let profile_root = tempfile::tempdir().expect("create profile root");
    let old_root = old_root.path().abs();
    let new_root = new_root.path().abs();
    let profile_root = profile_root.path().abs();
    session_configuration.workspace_roots = vec![old_root.clone()];

    let file_system_sandbox_policy =
        FileSystemSandboxPolicy::restricted(vec![FileSystemSandboxEntry {
            path: FileSystemPath::Special {
                value: FileSystemSpecialPath::project_roots(/*subpath*/ None),
            },
            access: FileSystemAccessMode::Write,
        }]);
    let permission_profile = PermissionProfile::from_runtime_permissions(
        &file_system_sandbox_policy,
        NetworkSandboxPolicy::Restricted,
    );

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            workspace_roots: Some(vec![new_root.clone()]),
            permission_profile: Some(permission_profile),
            active_permission_profile: Some(ActivePermissionProfile::new("dev")),
            profile_workspace_roots: Some(vec![profile_root.clone()]),
            ..Default::default()
        })
        .expect("permission profile update should succeed");

    let updated_policy = updated.file_system_sandbox_policy();
    assert!(updated_policy.can_write_path_with_cwd(new_root.as_path(), updated.cwd.as_path()));
    assert!(!updated_policy.can_write_path_with_cwd(old_root.as_path(), updated.cwd.as_path()));
    assert_eq!(
        updated.active_permission_profile(),
        Some(ActivePermissionProfile::new("dev"))
    );
    assert_eq!(updated.profile_workspace_roots(), &[profile_root]);
}

#[tokio::test]
async fn session_configuration_apply_retargets_implicit_workspace_root_on_cwd_update() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let old_root = tempfile::tempdir().expect("create old root");
    let new_root = tempfile::tempdir().expect("create new root");
    let extra_root = tempfile::tempdir().expect("create extra root");
    let old_root = old_root.path().abs();
    let new_root = new_root.path().abs();
    let extra_root = extra_root.path().abs();
    session_configuration.cwd = old_root.clone();
    session_configuration.workspace_roots = vec![old_root.clone(), extra_root.clone()];

    let file_system_sandbox_policy =
        FileSystemSandboxPolicy::restricted(vec![FileSystemSandboxEntry {
            path: FileSystemPath::Special {
                value: FileSystemSpecialPath::project_roots(/*subpath*/ None),
            },
            access: FileSystemAccessMode::Write,
        }]);
    let permission_profile = PermissionProfile::from_runtime_permissions(
        &file_system_sandbox_policy,
        NetworkSandboxPolicy::Restricted,
    );
    session_configuration
        .set_permission_profile_for_tests(permission_profile)
        .expect("set permission profile");

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            cwd: Some(new_root.to_path_buf()),
            ..Default::default()
        })
        .expect("cwd-only update should succeed");

    assert_eq!(
        updated.workspace_roots,
        vec![new_root.clone(), extra_root.clone()]
    );
    let updated_policy = updated.file_system_sandbox_policy();
    assert!(updated_policy.can_write_path_with_cwd(new_root.as_path(), updated.cwd.as_path()));
    assert!(updated_policy.can_write_path_with_cwd(extra_root.as_path(), updated.cwd.as_path()));
    assert!(!updated_policy.can_write_path_with_cwd(old_root.as_path(), updated.cwd.as_path()));
}

#[cfg_attr(windows, ignore)]
#[tokio::test]
async fn new_default_turn_uses_config_aware_skills_for_role_overrides() {
    let (session, _turn_context) = make_session_and_context().await;
    let parent_config = session.get_config().await;
    let codex_home = parent_config.codex_home.clone();
    let skill_dir = codex_home.join("skills").join("demo");
    std::fs::create_dir_all(&skill_dir).expect("create skill dir");
    let skill_path = skill_dir.join("SKILL.md");
    std::fs::write(
        &skill_path,
        "---\nname: demo-skill\ndescription: demo description\n---\n\n# Body\n",
    )
    .expect("write skill");

    let skill_fs = session
        .services
        .environment_manager
        .default_environment()
        .map(|environment| environment.get_filesystem())
        .unwrap_or_else(|| std::sync::Arc::clone(&file_system::LOCAL_FS));
    let parent_outcome = session
        .services
        .skill_service
        .skills_for_cwd(
            &crate::build_skill_service_input_from_config(&parent_config, Vec::new()),
            /*force_reload*/ true,
            Some(Arc::clone(&skill_fs)),
        )
        .await;
    let parent_skill = parent_outcome
        .skills
        .iter()
        .find(|skill| skill.name == "demo-skill")
        .expect("demo skill should be discovered");
    assert_eq!(parent_outcome.is_skill_enabled(parent_skill), true);

    let role_path = codex_home.join("skills-role.toml");
    std::fs::write(
        &role_path,
        format!(
            r#"developer_instructions = "Stay focused"

[[skills.config]]
path = "{}"
enabled = false
"#,
            skill_path.display()
        ),
    )
    .expect("write role config");

    let mut child_config = (*parent_config).clone();
    child_config.agent_roles.insert(
        "custom".to_string(),
        crate::config::AgentRoleConfig {
            description: None,
            config_file: Some(role_path.to_path_buf()),
            nickname_candidates: None,
            ..Default::default()
        },
    );
    crate::agent::role::apply_role_to_config(&mut child_config, Some("custom"))
        .await
        .expect("custom role should apply");

    {
        let mut state = session.state.lock().await;
        state.session_configuration.original_config_do_not_use = Arc::new(child_config);
    }

    let child_turn = session
        .new_default_turn_with_sub_id("role-skill-turn".to_string())
        .await;
    let child_skill = child_turn
        .turn_skills
        .outcome
        .skills
        .iter()
        .find(|skill| skill.name == "demo-skill")
        .expect("demo skill should be discovered");
    assert_eq!(
        child_turn.turn_skills.outcome.is_skill_enabled(child_skill),
        false
    );
}

#[tokio::test]
async fn session_configuration_apply_retargets_legacy_workspace_root_on_cwd_update() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let workspace = tempfile::tempdir().expect("create temp dir");
    let original_cwd = workspace.path().join("repo-a").abs();
    let project_root = workspace.path().join("repo-b").abs();
    session_configuration.cwd = original_cwd.clone();
    session_configuration.workspace_roots = vec![session_configuration.cwd.clone()];
    let sandbox_policy = SandboxPolicy::WorkspaceWrite {
        writable_roots: Vec::new(),
        network_access: false,
        exclude_tmpdir_env_var: true,
        exclude_slash_tmp: true,
    };
    let file_system_sandbox_policy = FileSystemSandboxPolicy::from_legacy_sandbox_policy_for_cwd(
        &sandbox_policy,
        &session_configuration.cwd,
    );
    session_configuration
        .set_permission_profile_for_tests(
            PermissionProfile::from_runtime_permissions_with_enforcement(
                SandboxEnforcement::from_legacy_sandbox_policy(&sandbox_policy),
                &file_system_sandbox_policy,
                NetworkSandboxPolicy::from(&sandbox_policy),
            ),
        )
        .expect("set permission profile");

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            cwd: Some(project_root.to_path_buf()),
            ..Default::default()
        })
        .expect("cwd-only update should succeed");

    assert_eq!(updated.workspace_roots, vec![project_root.clone()]);
    assert!(
        updated
            .file_system_sandbox_policy()
            .can_write_path_with_cwd(project_root.as_path(), updated.cwd.as_path()),
        "cwd-only update should keep the new cwd writable"
    );
    assert!(
        !updated
            .file_system_sandbox_policy()
            .can_write_path_with_cwd(original_cwd.as_path(), updated.cwd.as_path()),
        "cwd-only update should not keep the old implicit cwd writable"
    );
}

#[tokio::test]
async fn session_configuration_apply_preserves_absolute_cwd_write_root_on_cwd_update() {
    let mut session_configuration = make_session_configuration_for_tests().await;
    let workspace = tempfile::tempdir().expect("create temp dir");
    let original_cwd = workspace.path().join("repo-a");
    let next_cwd = workspace.path().join("repo-b");
    std::fs::create_dir_all(&original_cwd).expect("create original cwd");
    std::fs::create_dir_all(&next_cwd).expect("create next cwd");
    let original_cwd = original_cwd.abs();

    session_configuration.cwd = original_cwd.clone();
    let file_system_sandbox_policy = FileSystemSandboxPolicy::restricted(vec![
        FileSystemSandboxEntry {
            path: FileSystemPath::Special {
                value: FileSystemSpecialPath::Root,
            },
            access: FileSystemAccessMode::Read,
        },
        FileSystemSandboxEntry {
            path: FileSystemPath::Path {
                path: original_cwd.clone(),
            },
            access: FileSystemAccessMode::Write,
        },
    ]);
    session_configuration
        .set_permission_profile_for_tests(
            PermissionProfile::from_runtime_permissions_with_enforcement(
                SandboxEnforcement::Managed,
                &file_system_sandbox_policy,
                NetworkSandboxPolicy::Restricted,
            ),
        )
        .expect("set permission profile");

    let updated = session_configuration
        .apply(&SessionSettingsUpdate {
            cwd: Some(next_cwd.clone()),
            ..Default::default()
        })
        .expect("cwd-only update should succeed");

    assert_eq!(
        updated.file_system_sandbox_policy(),
        file_system_sandbox_policy
    );
    assert!(
        updated
            .file_system_sandbox_policy()
            .can_write_path_with_cwd(original_cwd.as_path(), updated.cwd.as_path()),
        "absolute grant to the old cwd must remain writable"
    );
    assert!(
        !updated
            .file_system_sandbox_policy()
            .can_write_path_with_cwd(next_cwd.as_path(), updated.cwd.as_path()),
        "cwd-only update must not reinterpret an absolute old-cwd grant as :workspace_roots"
    );
}

#[tokio::test]
async fn session_update_settings_does_not_rewrite_sticky_environment_cwds() {
    let (session, turn_context) = make_session_and_context().await;
    // A relative cwd update is resolved against the process current directory
    // (`SessionConfiguration::apply` uses `AbsolutePathBuf::relative_to_current_dir`),
    // not against the session cwd. Session-relative resolution would be a
    // separate product design change; assert today's behavior here.
    let updated_cwd =
        utils_absolute_path::AbsolutePathBuf::current_dir().expect("process cwd").join("project");
    std::fs::create_dir_all(updated_cwd.as_path()).expect("create project dir");

    session
        .update_settings(SessionSettingsUpdate {
            cwd: Some(PathBuf::from("project")),
            ..Default::default()
        })
        .await
        .expect("cwd update should succeed");

    let session_cwd = {
        let state = session.state.lock().await;
        state.session_configuration.cwd.clone()
    };
    let config = session.get_config().await;
    let next_turn = session.new_default_turn().await;

    assert_eq!(session_cwd, updated_cwd);
    #[allow(deprecated)]
    let turn_cwd = turn_context.cwd.clone();
    #[allow(deprecated)]
    let next_turn_cwd = next_turn.cwd.clone();
    assert_eq!(config.cwd, turn_cwd);
    assert_eq!(next_turn_cwd, updated_cwd);
    assert_eq!(next_turn.config.cwd, updated_cwd);
}

#[tokio::test]
async fn relative_cwd_update_without_environments_resolves_under_process_cwd() {
    let (session, _turn_context) = make_session_and_context().await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.environments = Vec::new();
    }
    // Relative cwd updates resolve against the process current directory, not the
    // session cwd (see `SessionConfiguration::apply`). Assert that real behavior.
    let updated_cwd =
        utils_absolute_path::AbsolutePathBuf::current_dir().expect("process cwd").join("project");
    std::fs::create_dir_all(updated_cwd.as_path()).expect("create project dir");

    session
        .update_settings(SessionSettingsUpdate {
            cwd: Some(PathBuf::from("project")),
            ..Default::default()
        })
        .await
        .expect("cwd update should succeed");

    let state = session.state.lock().await;
    assert_eq!(state.session_configuration.cwd, updated_cwd);
    assert!(state.session_configuration.environments.is_empty());
}

#[tokio::test]
async fn cwd_update_does_not_rewrite_sticky_environment_cwd() {
    let (session, _turn_context) = make_session_and_context().await;
    let environment_cwd = {
        let mut state = session.state.lock().await;
        let original_cwd = state.session_configuration.cwd.clone();
        let environment_cwd = original_cwd.join("environment");
        state.session_configuration.environments = vec![TurnEnvironmentSelection {
            environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
            cwd: environment_cwd.clone(),
        }];
        environment_cwd
    };
    // Relative cwd updates resolve against the process current directory, not the
    // session cwd (see `SessionConfiguration::apply`). The sticky environment cwd
    // must remain untouched by such an update.
    let updated_cwd =
        utils_absolute_path::AbsolutePathBuf::current_dir().expect("process cwd").join("project");
    std::fs::create_dir_all(updated_cwd.as_path()).expect("create project dir");

    session
        .update_settings(SessionSettingsUpdate {
            cwd: Some(PathBuf::from("project")),
            ..Default::default()
        })
        .await
        .expect("cwd update should succeed");

    let state = session.state.lock().await;
    assert_eq!(state.session_configuration.cwd, updated_cwd);
    assert_eq!(
        state.session_configuration.environments[0].cwd,
        environment_cwd
    );
}

#[tokio::test]
async fn absolute_cwd_update_with_turn_environment_is_allowed() {
    let (session, _turn_context, _rx) = make_session_and_context_with_rx().await;
    let absolute_cwd = {
        let state = session.state.lock().await;
        state.session_configuration.cwd.join("absolute-turn")
    };
    std::fs::create_dir_all(absolute_cwd.as_path()).expect("create absolute turn dir");

    let turn_context = session
        .new_turn_with_sub_id(
            "sub-1".to_string(),
            SessionSettingsUpdate {
                cwd: Some(absolute_cwd.to_path_buf()),
                environments: Some(vec![TurnEnvironmentSelection {
                    environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
                    cwd: absolute_cwd.clone(),
                }]),
                ..Default::default()
            },
        )
        .await
        .expect("absolute cwd with explicit environments should succeed");

    #[allow(deprecated)]
    let turn_cwd = turn_context.cwd.clone();
    assert_eq!(turn_cwd, absolute_cwd);
    assert_eq!(turn_context.config.cwd, absolute_cwd);
    assert_eq!(turn_context.environments.turn_environments.len(), 1);
}

#[tokio::test]
async fn session_new_fails_when_zsh_fork_enabled_without_zsh_path() {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let mut config = build_test_config(codex_home.path()).await;
    config
        .features
        .enable(Feature::ShellZshFork)
        .expect("test config should allow shell_zsh_fork");
    config.zsh_path = None;
    let config = Arc::new(config);

    let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("Test API Key"));
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort: config.model_reasoning_effort.clone(),
            developer_instructions: None,
        },
    };
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: Vec::new(),
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };

    let (tx_event, _rx_event) = async_channel::unbounded();
    let (agent_status_tx, _agent_status_rx) = watch::channel(AgentStatus::PendingInit);
    let plugins_manager = Arc::new(PluginsManager::new(config.codex_home.to_path_buf()));
    let mcp_service: Arc<dyn mcp_service::McpServiceApi> = Arc::new(
        mcp_service::McpService::new(Arc::new(approval_service::ApprovalService)),
    );
    let skill_service = Arc::new(SkillService::new(
        config.codex_home.clone(),
        /*bundled_skills_enabled*/ true,
    ));
    let auth_runtime: auth_types::SharedAuthRuntime = auth_manager.clone();
    let provider_auth_manager = login::model_provider_auth_manager(Some(auth_manager));
    let model_provider_factory = crate::test_support::model_provider_factory_for_tests();
    let model_transport_state = Arc::new(model_service::ModelTransportStateRegistry::default());
    let model_service = build_test_model_service_with_transport_state(
        config.as_ref(),
        &session_configuration,
        provider_auth_manager.clone(),
        Arc::clone(&model_provider_factory),
        Arc::clone(&model_transport_state),
    );
    let command_service = Arc::new(command_service::CommandService::new());
    let result = Session::new(
        session_configuration,
        Arc::clone(&config),
        "11111111-1111-4111-8111-111111111111".to_string(),
        auth_runtime,
        provider_auth_manager,
        model_transport_state,
        model_provider_factory,
        Arc::new(ExecPolicyManager::default()),
        Arc::new(crate::EmptyExecPolicyLoader),
        tx_event,
        agent_status_tx,
        InitialHistory::New,
        SessionSource::Exec,
        skill_service,
        plugins_manager,
        mcp_service,
        Arc::new(mcp_service::DefaultMcpAuthRuntime),
        Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        Arc::new(model_service::DefaultApiRuntimeFactory::default()),
        Arc::new(otel::OtelSessionTelemetryFactory),
        Arc::new(memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider),
        model_service,
        Arc::new(hooks_api::DisabledHookRuntimeFactory),
        Arc::new(sandboxing_api::DisabledSandboxRuntime),
        Arc::new(network_proxy::DefaultNetworkProxyRuntimeFactory),
        command_service,
        Arc::new(extension_api::ExtensionRegistryBuilder::new().build()),
        AgentControl::default(),
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        /*analytics_events_client*/ None,
        thread_store_for_test_config(config.as_ref()),
        /*state_db*/ None,
        Arc::new(thread_store::DefaultLiveThreadFactory),
        rollout_trace::ThreadTraceContext::disabled(),
        /*attestation_provider*/ None,
        Arc::new(crate::ActiveEventSubscriptionTracker::default()),
        Arc::new(openai_files_api::DisabledOpenAiFileUploader),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeService),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        Arc::new(approval_service::ApprovalService),
        Arc::new(goal_service::GoalService),
        Arc::new(DisabledToolServiceForTests),
        crate::StartupPrewarmPolicy::Schedule,
        /*init_timings*/ None,
    )
    .await;

    let err = match result {
        Ok(_) => panic!("expected startup to fail"),
        Err(err) => err,
    };
    let msg = format!("{err:#}");
    assert!(msg.contains("zsh fork feature enabled, but `zsh_path` is not configured"));
}

#[tokio::test]
async fn run_config_persistence_failure_does_not_change_live_configuration() {
    let (session, _) = make_session_and_context().await;
    let before = session.thread_config_snapshot().await;
    let requested_effort = if before.reasoning_effort == Some(ReasoningEffortConfig::HIGH) {
        Some(ReasoningEffortConfig::LOW)
    } else {
        Some(ReasoningEffortConfig::HIGH)
    };

    let error = session
        .update_run_config(ThreadRunConfig {
            model: before.model.clone(),
            model_provider: before.model_provider_id.clone(),
            reasoning_effort: requested_effort.clone(),
            service_tier: before.service_tier.clone(),
        })
        .await
        .expect_err("test session has no durable live thread");

    assert!(
        error
            .to_string()
            .contains("Session persistence is disabled"),
        "unexpected error: {error}"
    );
    let after = session.thread_config_snapshot().await;
    assert_eq!(after.model, before.model);
    assert_eq!(after.model_provider_id, before.model_provider_id);
    assert_eq!(after.reasoning_effort, before.reasoning_effort);
    assert_eq!(after.service_tier, before.service_tier);
}

fn user_input_with_current_turn_context(text: &str) -> Op {
    Op::UserInputWithTurnContext {
        items: vec![UserInput::Text {
            text: text.to_string(),
            text_elements: Vec::new(),
        }],
        environments: None,
        final_output_json_schema: None,
        responsesapi_client_metadata: None,
        cwd: None,
        workspace_roots: None,
        profile_workspace_roots: None,
        approval_policy: None,
        approvals_reviewer: None,
        sandbox_policy: None,
        permission_profile: None,
        active_permission_profile: None,
        windows_sandbox_level: None,
        model: None,
        model_provider: None,
        effort: None,
        summary: None,
        service_tier: None,
        collaboration_mode: None,
        personality: None,
    }
}

async fn assert_blocking_run_config_append_serializes_turn(fail_append: bool) {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let inner = session
        .services
        .live_thread
        .clone()
        .expect("attached live thread");
    let append_started = Arc::new(Semaphore::new(0));
    let append_release = Arc::new(Semaphore::new(0));
    session.services.live_thread = Some(Arc::new(BlockingRunConfigLiveThread {
        inner,
        append_started: Arc::clone(&append_started),
        append_release: Arc::clone(&append_release),
        fail_append,
    }));
    let session = Arc::new(session);
    let before = session.thread_config_snapshot().await;
    let requested_effort = if before.reasoning_effort == Some(ReasoningEffortConfig::HIGH) {
        Some(ReasoningEffortConfig::LOW)
    } else {
        Some(ReasoningEffortConfig::HIGH)
    };
    let requested = ThreadRunConfig {
        model: before.model.clone(),
        model_provider: before.model_provider_id.clone(),
        reasoning_effort: requested_effort.clone(),
        service_tier: before.service_tier.clone(),
    };

    let update_session = Arc::clone(&session);
    let update = tokio::spawn(async move { update_session.update_run_config(requested).await });
    append_started
        .acquire()
        .await
        .expect("run config append should start")
        .forget();

    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        handlers::user_input_or_turn_inner(
            &turn_session,
            "concurrent-turn".to_string(),
            user_input_with_current_turn_context("after apply"),
        )
        .await;
    });
    tokio::task::yield_now().await;
    assert!(
        !turn.is_finished(),
        "turn must wait while the run config append holds the settings lock"
    );

    append_release.add_permits(1);
    let update_result = update.await.expect("run config update task should join");
    turn.await.expect("concurrent turn task should join");

    let after = session.thread_config_snapshot().await;
    if fail_append {
        assert!(update_result.is_err());
        assert_eq!(after.model, before.model);
        assert_eq!(after.model_provider_id, before.model_provider_id);
        assert_eq!(after.reasoning_effort, before.reasoning_effort);
        assert_eq!(after.service_tier, before.service_tier);
    } else {
        update_result.expect("durable run config update should succeed");
        assert_eq!(after.model, before.model);
        assert_eq!(after.model_provider_id, before.model_provider_id);
        assert_eq!(after.reasoning_effort, requested_effort);
        assert_eq!(after.service_tier, before.service_tier);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn run_config_append_blocks_concurrent_turn_until_committed_without_lost_update() {
    assert_blocking_run_config_append_serializes_turn(/*fail_append*/ false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_run_config_append_releases_concurrent_turn_with_old_configuration() {
    assert_blocking_run_config_append_serializes_turn(/*fail_append*/ true).await;
}

fn install_unlocked_turn_build_hook(
    session: &Session,
) -> (Arc<Semaphore>, Arc<Semaphore>) {
    let entered = Arc::new(Semaphore::new(0));
    let release = Arc::new(Semaphore::new(0));
    *session
        .unlocked_turn_build_hook
        .try_lock()
        .expect("hook lock") = Some(Arc::new(UnlockedTurnBuildHook {
        entered: Arc::clone(&entered),
        release: Arc::clone(&release),
    }));
    (entered, release)
}

async fn wait_hook_entered(entered: &Semaphore) {
    entered
        .acquire()
        .await
        .expect("build hook should remain open")
        .forget();
}

fn release_hook(release: &Semaphore) {
    release.add_permits(1);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn unlocked_turn_build_does_not_block_resume_metadata() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);

    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        handlers::user_input_or_turn_inner(
            &turn_session,
            "unlocked-build-turn".to_string(),
            user_input_with_current_turn_context("while building"),
        )
        .await;
    });
    // The turn has applied its settings and released the lock; it is now parked
    // inside the unlocked build phase.
    wait_hook_entered(entered.as_ref()).await;
    assert!(
        !turn.is_finished(),
        "turn must still be inside the unlocked build phase"
    );
    assert!(
        session.settings_update_lock.try_lock().is_ok(),
        "settings_update_lock must be free while the turn builds outside the lock"
    );

    let config = session.get_config().await;
    let resume = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        session.apply_persisted_resume_metadata(
            (*config).clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        ),
    )
    .await
    .expect("resume metadata must not wait on the unlocked turn build");
    resume.expect("resume metadata applies");

    release_hook(release.as_ref());
    tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish; a hang means the build never left the unlocked phase")
        .expect("turn task should join");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn turn_rebuilds_from_authoritative_config_when_settings_change_mid_build() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let before = session.thread_config_snapshot().await;
    let requested_effort = if before.reasoning_effort == Some(ReasoningEffortConfig::HIGH) {
        ReasoningEffortConfig::LOW
    } else {
        ReasoningEffortConfig::HIGH
    };
    let mode = {
        let state = session.state.lock().await;
        state.session_configuration.collaboration_mode.mode
    };

    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        let snapshot = {
            let _guard = turn_session.settings_update_lock.lock().await;
            turn_session
                .apply_turn_settings_locked(
                    "raced-build-turn".to_string(),
                    &SessionSettingsUpdate::default(),
                )
                .await
                .expect("turn settings apply")
        };
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });
    wait_hook_entered(entered.as_ref()).await;

    // A concurrent settings mutation lands after the turn captured its snapshot
    // but before it publishes the turn.
    session
        .update_settings(SessionSettingsUpdate {
            collaboration_mode: Some(CollaborationMode {
                mode,
                settings: Settings {
                    model: before.model.clone(),
                    reasoning_effort: Some(requested_effort.clone()),
                    developer_instructions: None,
                },
            }),
            ..Default::default()
        })
        .await
        .expect("concurrent settings update applies");

    release_hook(release.as_ref());
    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    assert_eq!(
        turn_context.reasoning_effort,
        Some(requested_effort),
        "published turn must use the concurrently applied settings, not the stale snapshot"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn turn_rebuilds_when_resume_metadata_changes_model_mid_build() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let before_model = session.thread_config_snapshot().await.model;
    let resumed_model = if before_model == "gpt-5.2-codex" {
        "gpt-5.1-codex".to_string()
    } else {
        "gpt-5.2-codex".to_string()
    };
    assert_ne!(before_model, resumed_model, "test needs a distinct model");

    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        let snapshot = {
            let _guard = turn_session.settings_update_lock.lock().await;
            turn_session
                .apply_turn_settings_locked(
                    "resume-raced-turn".to_string(),
                    &SessionSettingsUpdate::default(),
                )
                .await
                .expect("turn settings apply")
        };
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });
    wait_hook_entered(entered.as_ref()).await;

    let mut resume_config = (*session.get_config().await).clone();
    resume_config.model = Some(resumed_model.clone());
    session
        .apply_persisted_resume_metadata(
            resume_config.clone(),
            resume_config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("resume metadata applies");

    release_hook(release.as_ref());
    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    assert_eq!(
        turn_context.model_info.slug, resumed_model,
        "turn built across a resume-metadata model change must use the new model"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn turn_never_publishes_stale_snapshot_under_repeated_contention() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let before = session.thread_config_snapshot().await;
    let mode = {
        let state = session.state.lock().await;
        state.session_configuration.collaboration_mode.mode
    };

    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        let snapshot = {
            let _guard = turn_session.settings_update_lock.lock().await;
            turn_session
                .apply_turn_settings_locked(
                    "repeat-contention-turn".to_string(),
                    &SessionSettingsUpdate::default(),
                )
                .await
                .expect("turn settings apply")
        };
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });

    // Contend on every unlocked attempt: two unlocked builds plus the locked
    // fallback must each see a newer settings revision.
    let mut expected_effort = before.reasoning_effort;
    for _ in 0..2 {
        wait_hook_entered(entered.as_ref()).await;
        expected_effort = if expected_effort == Some(ReasoningEffortConfig::HIGH) {
            Some(ReasoningEffortConfig::LOW)
        } else {
            Some(ReasoningEffortConfig::HIGH)
        };
        session
            .update_settings(SessionSettingsUpdate {
                collaboration_mode: Some(CollaborationMode {
                    mode,
                    settings: Settings {
                        model: before.model.clone(),
                        reasoning_effort: expected_effort.clone(),
                        developer_instructions: None,
                    },
                }),
                ..Default::default()
            })
            .await
            .expect("concurrent settings update applies");
        release_hook(release.as_ref());
    }

    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    assert_eq!(
        turn_context.reasoning_effort, expected_effort,
        "a turn must never publish a snapshot superseded by repeated settings changes"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn conflict_rebuild_preserves_turn_local_environments() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let base = session.thread_config_snapshot().await;
    let mode = {
        let state = session.state.lock().await;
        state.session_configuration.collaboration_mode.mode
    };
    let turn_cwd = base.cwd.join("turn-local-dir");
    std::fs::create_dir_all(turn_cwd.as_path()).expect("create turn-local dir");
    let turn_local_environments = Some(vec![TurnEnvironmentSelection {
        environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
        cwd: turn_cwd.clone(),
    }]);

    let turn_session = Arc::clone(&session);
    let turn_local_for_task = turn_local_environments.clone();
    let turn = tokio::spawn(async move {
        let snapshot = {
            let _guard = turn_session.settings_update_lock.lock().await;
            turn_session
                .apply_turn_settings_locked(
                    "turn-local-env".to_string(),
                    &SessionSettingsUpdate {
                        environments: turn_local_for_task,
                        ..Default::default()
                    },
                )
                .await
                .expect("turn settings apply")
        };
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });

    wait_hook_entered(entered.as_ref()).await;
    session
        .update_settings(SessionSettingsUpdate {
            collaboration_mode: Some(CollaborationMode {
                mode,
                settings: Settings {
                    model: base.model.clone(),
                    reasoning_effort: base.reasoning_effort,
                    developer_instructions: None,
                },
            }),
            ..Default::default()
        })
        .await
        .expect("concurrent settings update applies");
    release_hook(release.as_ref());

    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    let primary = turn_context
        .environments
        .primary()
        .expect("turn should keep its turn-local environment");
    assert_eq!(
        primary.cwd, turn_cwd,
        "conflict rebuild must not replace a turn-local environment with sticky session state"
    );
}

async fn apply_compact_with_user_instructions(session: &Session, user_instructions: &str) {
    session
        .replace_compacted_history_with_context_fact(
            Vec::new(),
            Vec::new(),
            None,
            CompactedItem {
                message: "summary".to_string(),
                replacement_history: Some(Vec::new()),
                visible_replacement_history_len: None,
            },
            RolloutItem::EventMsg(EventMsg::ItemCompleted(ItemCompletedEvent {
                thread_id: session.conversation_id,
                turn_id: "compact-turn".to_string(),
                item: TurnItem::InjectedContext(protocol::items::InjectedContextItem {
                    id: "compact-init".to_string(),
                    kind: None,
                    injection_reason: Some("compaction".to_string()),
                    title: "compaction".to_string(),
                    preview: String::new(),
                    sections: Vec::new(),
                }),
                completed_at_ms: 0,
            })),
            Some(user_instructions.to_string()),
        )
        .await
        .expect("compact context fact applies");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn compact_publishes_commit_revision_so_next_turn_builds_unlocked_once() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let compacted_instructions = "instructions after compaction";

    apply_compact_with_user_instructions(session.as_ref(), compacted_instructions).await;
    let (revision, commit_revision) = {
        let state = session.state.lock().await;
        (state.settings_revision, state.settings_commit_revision)
    };
    assert_eq!(
        commit_revision, revision,
        "compact must leave no assigned-but-uncommitted settings revision"
    );

    let snapshot = {
        let _guard = session.settings_update_lock.lock().await;
        session
            .apply_turn_settings_locked(
                "post-compact-turn".to_string(),
                &SessionSettingsUpdate::default(),
            )
            .await
            .expect("turn settings apply")
    };
    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });

    wait_hook_entered(entered.as_ref()).await;
    release_hook(release.as_ref());
    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");

    // Only one permit was released, so a second unlocked attempt would hang;
    // reaching this point proves the first attempt published.
    assert_eq!(
        entered.available_permits(),
        0,
        "turn build must not retry after a compact-committed session"
    );
    assert_eq!(
        turn_context.user_instructions.as_deref(),
        Some(compacted_instructions),
        "turn after compact must use the compacted user instructions"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn compact_interleaved_with_settings_update_never_publishes_stale_snapshot() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let before = session.thread_config_snapshot().await;
    let mode = {
        let state = session.state.lock().await;
        state.session_configuration.collaboration_mode.mode
    };
    let requested_effort = if before.reasoning_effort == Some(ReasoningEffortConfig::HIGH) {
        ReasoningEffortConfig::LOW
    } else {
        ReasoningEffortConfig::HIGH
    };

    let snapshot = {
        let _guard = session.settings_update_lock.lock().await;
        session
            .apply_turn_settings_locked(
                "compact-raced-turn".to_string(),
                &SessionSettingsUpdate::default(),
            )
            .await
            .expect("turn settings apply")
    };
    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });

    wait_hook_entered(entered.as_ref()).await;
    apply_compact_with_user_instructions(session.as_ref(), "raced compact instructions").await;
    session
        .update_settings(SessionSettingsUpdate {
            collaboration_mode: Some(CollaborationMode {
                mode,
                settings: Settings {
                    model: before.model.clone(),
                    reasoning_effort: Some(requested_effort.clone()),
                    developer_instructions: None,
                },
            }),
            ..Default::default()
        })
        .await
        .expect("concurrent settings update applies");
    release_hook(release.as_ref());

    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    assert_eq!(
        turn_context.reasoning_effort,
        Some(requested_effort),
        "a turn racing a compact plus settings update must publish the newest settings"
    );
    assert_eq!(
        turn_context.user_instructions.as_deref(),
        Some("raced compact instructions"),
        "a turn racing a compact must publish the compacted instructions"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn discarded_turn_attempt_does_not_rewrite_mcp_policy() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let (entered, release) = install_unlocked_turn_build_hook(&session);
    let session = Arc::new(session);
    let before = session.thread_config_snapshot().await;
    let mode = {
        let state = session.state.lock().await;
        state.session_configuration.collaboration_mode.mode
    };

    let snapshot = {
        let _guard = session.settings_update_lock.lock().await;
        session
            .apply_turn_settings_locked(
                "discarded-attempt-turn".to_string(),
                &SessionSettingsUpdate::default(),
            )
            .await
            .expect("turn settings apply")
    };
    let turn_session = Arc::clone(&session);
    let turn = tokio::spawn(async move {
        turn_session
            .build_turn_from_snapshot(snapshot, /*final_output_json_schema*/ None)
            .await
            .expect("turn build should succeed")
    });

    // Park the first (soon-to-be-discarded) attempt, then supersede it.
    wait_hook_entered(entered.as_ref()).await;
    let newest_effort = if before.reasoning_effort == Some(ReasoningEffortConfig::HIGH) {
        ReasoningEffortConfig::LOW
    } else {
        ReasoningEffortConfig::HIGH
    };
    session
        .update_settings(SessionSettingsUpdate {
            collaboration_mode: Some(CollaborationMode {
                mode,
                settings: Settings {
                    model: before.model.clone(),
                    reasoning_effort: Some(newest_effort.clone()),
                    developer_instructions: None,
                },
            }),
            ..Default::default()
        })
        .await
        .expect("concurrent settings update applies");

    let syncs_before_resume = session
        .mcp_policy_sync_count
        .load(std::sync::atomic::Ordering::SeqCst);
    release_hook(release.as_ref());
    let turn_context = tokio::time::timeout(std::time::Duration::from_secs(10), turn)
        .await
        .expect("turn task must finish within the timeout")
        .expect("turn task should join");
    assert_eq!(turn_context.reasoning_effort, Some(newest_effort));

    // Exactly one MCP sync for the published build: the superseded attempt must
    // not have written shared MCP state while it was parked.
    assert_eq!(
        session
            .mcp_policy_sync_count
            .load(std::sync::atomic::Ordering::SeqCst),
        syncs_before_resume + 1,
        "a discarded attempt must not sync MCP policy; only the published build may"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn compact_during_settings_side_effects_does_not_forge_commit() {
    let (mut session, _) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let session = Arc::new(session);

    // Simulate a settings mutation that holds the settings lock and has
    // assigned its configuration but not yet finished its in-lock side effects.
    let settings_guard = session.settings_update_lock.lock().await;
    {
        let mut state = session.state.lock().await;
        state.session_configuration.user_instructions =
            UserInstructionsAssembly::restored(Some("in-flight".to_string()), None);
        state.bump_settings_revision();
    }
    let (assigned, committed_before) = {
        let state = session.state.lock().await;
        (state.settings_revision, state.settings_commit_revision)
    };
    assert_ne!(
        assigned, committed_before,
        "fixture must start in the assigned-but-uncommitted state"
    );

    // A compact landing inside that window must not publish the commit for the
    // in-flight mutation; otherwise turn start would accept stale hooks.
    //
    // The handle is cloned so the task keeps running after the timeout: if
    // compact were allowed to commit, it would already have forged the commit
    // revision by the time the timeout fires.
    let compact = tokio::spawn({
        let session = Arc::clone(&session);
        async move { apply_compact_with_user_instructions(session.as_ref(), "compact").await }
    });
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), compact)
            .await
            .is_err(),
        "compact must wait for settings_update_lock instead of forging a commit"
    );
    let (revision, commit_revision) = {
        let state = session.state.lock().await;
        (state.settings_revision, state.settings_commit_revision)
    };
    assert_ne!(
        commit_revision, revision,
        "compact must not advance the commit revision while a settings mutation is mid-commit"
    );

    // Release the in-flight mutation by completing its commit; the waiting
    // compact then lands on a fully committed state.
    session.bump_settings_revision_after_commit().await;
    drop(settings_guard);
    apply_compact_with_user_instructions(session.as_ref(), "compact").await;
    let (revision, commit_revision) = {
        let state = session.state.lock().await;
        (state.settings_revision, state.settings_commit_revision)
    };
    assert_eq!(
        commit_revision, revision,
        "after the in-flight commit completes, compact leaves a fully committed state"
    );
}

// todo: use online model info
pub(crate) async fn make_session_and_context() -> (Session, TurnContext) {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    make_session_and_context_in_home(codex_home.path()).await
}

/// Same as [`make_session_and_context`], but builds the session with an explicit
/// codex home (which also becomes the default cwd). Used by tests that need the
/// session cwd to be a real git repository so `collect_git_info` does real work.
pub(crate) async fn make_session_and_context_in_home(codex_home: &Path) -> (Session, TurnContext) {
    let (tx_event, _rx_event) = async_channel::unbounded();
    let config = build_test_config(codex_home).await;
    let config = Arc::new(config);
    let thread_id = ThreadId::default();
    let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("Test API Key"));
    let models_manager = models_manager_with_provider(
        &config.model_provider_id,
        config.codex_home.to_path_buf(),
        auth_manager.clone(),
        config.model_provider.clone(),
    );
    let agent_control = AgentControl::default();
    let exec_policy = Arc::new(ExecPolicyManager::default());
    let (agent_status_tx, _agent_status_rx) = watch::channel(AgentStatus::PendingInit);
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let reasoning_effort = config.model_reasoning_effort.clone();
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort,
            developer_instructions: None,
        },
    };
    let default_environments = vec![TurnEnvironmentSelection {
        environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
        cwd: config.cwd.clone(),
    }];
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: default_environments,
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };
    let per_turn_config =
        Session::build_per_turn_config(&session_configuration, session_configuration.cwd.clone());
    let model_info = construct_model_info_offline_for_tests(
        session_configuration.collaboration_mode.model(),
        &per_turn_config.to_models_manager_config(),
    );
    let session_telemetry = Arc::new(session_telemetry(
        thread_id,
        config.as_ref(),
        &model_info,
        session_configuration.session_source.clone(),
    )) as session_telemetry_api::SharedSessionTelemetry;

    let state = SessionState::new(session_configuration.clone());
    let plugins_manager = Arc::new(PluginsManager::new(config.codex_home.to_path_buf()));
    let skill_service = Arc::new(SkillService::new(
        config.codex_home.clone(),
        /*bundled_skills_enabled*/ true,
    ));
    let network_approval: Arc<dyn SessionNetworkApprovalApi> =
        Arc::new(NetworkApprovalService::default());
    let environment: Arc<dyn exec_server_api::ExecEnvironment> = Arc::new(
        exec_server::Environment::create_for_tests(/*exec_server_url*/ None)
            .expect("create environment"),
    );
    let command_service_state = Arc::new(command_service::CommandSessionState::new(
        config.background_terminal_max_timeout,
    ));
    let session_extension_data =
        extension_api::ExtensionData::new(agent_control.session_id().to_string());
    session_extension_data.insert(command_service_state.manager_handle());
    let thread_extension_data = extension_api::ExtensionData::new(thread_id.to_string());
    let provider_auth_manager =
        login::model_provider_auth_manager(Some(auth_manager.clone()));
    let model_provider_factory = crate::test_support::model_provider_factory_for_tests();
    let api_runtime_factory: SharedApiRuntimeFactory =
        Arc::new(model_service::DefaultApiRuntimeFactory::default());
    let model_transport_state = Arc::new(model_service::ModelTransportStateRegistry::default());
    let default_provider_id = session_configuration
        .original_config_do_not_use
        .model_provider_id
        .clone();
    let mut providers_by_id = config.model_providers.clone();
    providers_by_id.insert(
        default_provider_id.clone(),
        session_configuration.provider.clone(),
    );
    let model_service: SharedModelServiceApi =
        Arc::new(ModelService::from_runtime_deps_with_transport_state(
            ModelServiceRuntimeDeps {
                codex_home: config.codex_home.to_path_buf(),
                config_model_catalog: config.model_catalog.clone(),
                api_runtime_factory: Arc::clone(&api_runtime_factory),
                provider_auth_manager: provider_auth_manager.clone(),
                model_provider_factory: Arc::clone(&model_provider_factory),
                default_provider_id: Some(default_provider_id),
                default_provider: Some(session_configuration.provider.clone()),
                providers_by_id,
                model_metadata_overrides: config
                    .to_models_manager_config()
                    .model_metadata_overrides,
                model_supports_reasoning_summaries: config
                    .model_supports_reasoning_summaries,
                attestation_provider: None,
            },
            Arc::clone(&model_transport_state),
        ));
    let model_client_api = model_service
        .create_client(CreateModelClientRequest {
            selection: ModelSelectionPolicy {
                requested_model: Some(session_configuration.collaboration_mode.model().to_string()),
                provider_hint: Some(config.model_provider_id.clone()),
                allow_default_fallback: true,
                refresh: ModelCatalogRefresh::OnlineIfUncached,
            },
            image_provider: config.image_provider_id.clone(),
            installation_id: "11111111-1111-4111-8111-111111111111".to_string(),
            session_id: thread_id.into(),
            thread_id,
            session_source: session_configuration.session_source.clone(),
            reasoning_effort: session_configuration.collaboration_mode.reasoning_effort(),
            service_tier: crate::session::turn::model_service_tier(
                session_configuration.service_tier.as_deref(),
            ),
            verbosity: config.model_verbosity,
            chat_completions_max_tokens_by_model: config
                .model_options
                .iter()
                .filter(|model_option| model_option.provider == config.model_provider_id)
                .filter_map(|model_option| {
                    model_option
                        .max_tokens
                        .map(|max_tokens| (model_option.model.clone(), max_tokens))
                })
                .collect(),
            enable_request_compression: config.features.enabled(Feature::EnableRequestCompression),
            include_timing_metrics: config.features.enabled(Feature::RuntimeMetrics),
            beta_features_header: Session::build_model_client_beta_features_header(config.as_ref()),
        })
        .await
        .expect("create model client api for tests");

    let services = SessionServices {
        mcp_connection_manager: Arc::new(RwLock::new(Box::new(
            mcp_service::McpConnectionManager::new_uninitialized_with_permission_profile(
                &config.permissions.approval_policy,
                config.permissions.permission_profile(),
            ),
        ))),
        mcp_auth_runtime: Arc::new(mcp_service::DefaultMcpAuthRuntime),
        mcp_connection_runtime_factory: Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        network_proxy_runtime_factory: Arc::new(
            network_proxy::DefaultNetworkProxyRuntimeFactory,
        ),
        mcp_startup_cancellation_token: Mutex::new(CancellationToken::new()),
        command_service_state,
        command_service_api: Arc::new(command_service::CommandService::new()),
        shell_zsh_path: None,
        main_execve_wrapper_exe: config.main_execve_wrapper_exe.clone(),
        analytics_events_client: AnalyticsEventsClient::disabled(),
        hooks: std::sync::RwLock::new(Arc::new(Hooks::new(HooksConfig {
            legacy_notify_argv: config.notify.clone(),
            ..HooksConfig::default()
        })) as Arc<dyn hooks_api::HookRuntime>),
        hook_runtime_factory: Arc::new(hooks::HooksRuntimeFactory),
        rollout_thread_trace: rollout_trace::ThreadTraceContext::disabled(),
        user_shell: Arc::new(default_user_shell()),
        shell_snapshot_tx: watch::channel(None).0,
        show_raw_agent_reasoning: config.show_raw_agent_reasoning,
        exec_policy,
        exec_policy_loader: Arc::new(crate::EmptyExecPolicyLoader),
        auth_runtime: auth_manager.clone(),
        provider_auth_manager,
        model_transport_state,
        model_provider_factory,
        api_runtime_factory,
        session_telemetry_factory: Arc::new(otel::OtelSessionTelemetryFactory),
        memory_tool_developer_instructions_provider: Arc::new(
            memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider,
        ),
        model_service,
        sandbox_runtime: Arc::new(sandboxing_api::DisabledSandboxRuntime),
        session_telemetry: session_telemetry.clone(),
        tool_approvals: Mutex::new(ApprovalStore::default()),
        guardian_rejections: Mutex::new(std::collections::HashMap::new()),
        guardian_rejection_circuit_breaker: Mutex::new(Default::default()),
        runtime_handle: tokio::runtime::Handle::current(),
        skill_service,
        plugins_manager,
        mcp_service: Arc::new(mcp_service::McpService::new(Arc::new(
            approval_service::ApprovalService,
        ))),
        extensions: Arc::new(extension_api::ExtensionRegistryBuilder::new().build()),
        session_extension_data,
        thread_extension_data,
        agent_control,
        network_proxy: None,
        network_approval: Arc::clone(&network_approval),
        state_db: None,
        live_thread: None,
        thread_store: Arc::new(thread_store::LocalThreadStore::new(
            thread_store::LocalThreadStoreConfig::from_config(config.as_ref()),
            /*state_db*/ None,
        )),
        live_thread_factory: Arc::new(thread_store::DefaultLiveThreadFactory),
        attestation_provider: None,
        active_event_subscriptions: Arc::new(crate::ActiveEventSubscriptionTracker::default()),
        model_client_api,
        openai_file_uploader: Arc::new(openai_files_api::DisabledOpenAiFileUploader),
        code_mode_service: Arc::new(code_mode_api::DisabledCodeModeRuntimeService),
        code_mode_runtime_factory: Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        approval_service: Arc::new(approval_service::ApprovalService),
        goal_service: Arc::new(goal_service::GoalService),
        tool_service: Arc::new(DisabledToolServiceForTests),
        environment_manager: Arc::new(exec_server::EnvironmentManager::default_for_tests()),
    };

    let effective_skill_roots = services
        .plugins_manager
        .effective_skill_roots_for_config(&per_turn_config.plugins_config_input())
        .await;
    let skills_input =
        crate::build_skill_service_input_from_config(&per_turn_config, effective_skill_roots);
    let skill_fs = environment.get_filesystem();
    let skills_outcome = Arc::new(
        services
            .skill_service
            .skills_for_config(&skills_input, Some(Arc::clone(&skill_fs)))
            .await,
    );
    let available_models = models_manager
        .try_list_models()
        .expect("available models for tests");
    let turn_environments = turn_environments_for_tests(&environment, &session_configuration.cwd);
    let auth_runtime: auth_types::SharedAuthRuntime = auth_manager.clone();
    let turn_context = Session::make_turn_context(
        thread_id,
        SessionId::from(thread_id),
        Some(auth_runtime),
        login::model_provider_auth_manager(Some(Arc::clone(&auth_manager))),
        services.model_provider_factory.as_ref(),
        &session_telemetry,
        session_configuration.provider.clone(),
        &session_configuration,
        services.user_shell.as_ref(),
        services.shell_zsh_path.as_ref(),
        services.main_execve_wrapper_exe.as_ref(),
        per_turn_config,
        model_info,
        &available_models,
        /*network*/ None,
        turn_environments,
        session_configuration.cwd.clone(),
        "turn_id".to_string(),
        skills_outcome,
        /*goal_tools_supported*/ true,
        /*timings*/ None,
    )
    .await;

    let (mailbox, mailbox_rx) = crate::Mailbox::new();
    let session = Session {
        self_weak: std::sync::OnceLock::new(),
        conversation_id: thread_id,
        installation_id: "11111111-1111-4111-8111-111111111111".to_string(),
        tx_event,
        agent_status: agent_status_tx,
        out_of_band_elicitation_paused: watch::channel(false).0,
        state: Mutex::new(state),
        cache_usage: Arc::new(std::sync::Mutex::new(
            crate::cache_usage::CacheUsageState::new(thread_id.to_string()),
        )),
        cache_usage_write: Mutex::new(()),
        settings_update_lock: Mutex::new(()),
        managed_network_proxy_refresh_lock: Semaphore::new(/*permits*/ 1),
        features: config.features.clone(),
        pending_mcp_server_refresh_config: Mutex::new(None),
        active_turn: Mutex::new(None),
        preferred_terminal_size: std::sync::Mutex::new(None),
        mailbox,
        mailbox_rx: Mutex::new(mailbox_rx),
        idle_pending_input: Mutex::new(Vec::new()),
        last_system_error_message: Mutex::new(None),
        model_observed_display_events: Mutex::new(HashMap::new()),
        code_mode_output_budget: Arc::new(tokio::sync::Semaphore::new(8)),
        code_mode_output_error: Mutex::new(None),
        code_mode_output_wake: Mutex::new(None),
        code_mode_output_wake_cancellation: tokio_util::sync::CancellationToken::new(),
        mcp_idle_scan_handle: Mutex::new(None),
        mcp_idle_release_policy: Mutex::new(None),
        code_mode_output_commit: Mutex::new(Default::default()),
        display_rollout_items: Mutex::new(Vec::new().into()),
        prepared_prefix_fold_cache: Mutex::new(None),
        #[cfg(test)]
        prepared_prefix_fold_count: std::sync::atomic::AtomicUsize::new(0),
        display_presentation: Mutex::new(Default::default()),
        native_submissions_in_handoff: Arc::default(),
        scheduler: Mutex::new(()),
        code_mode_continuations: Mutex::new(Default::default()),
        code_mode_shutdown_tasks: Mutex::new(Vec::new()),
        force_wait_command_for_tests: std::sync::atomic::AtomicBool::new(false),
        goal_continuation_before_launch_hook: Mutex::new(None),
        unlocked_turn_build_hook: Mutex::new(None),
        mcp_policy_sync_count: std::sync::atomic::AtomicUsize::new(0),
        rollout_materialize_count: std::sync::atomic::AtomicUsize::new(0),
        goal_runtime: agent_runtime::GoalRuntimeState::new(),
        guardian_review_session: crate::session::session::approval_review_session_impl::GuardianReviewSessionManager::default(),
        services,
        next_internal_sub_id: AtomicU64::new(0),
        thread_wait: crate::session::thread_wait::ThreadWaitState::default(),
        plugin_cache_config_version: std::sync::Mutex::new(None),
        skill_cache_config_version: std::sync::Mutex::new(None),
    };

    (session, turn_context)
}

async fn make_session_with_config(
    mutator: impl FnOnce(&mut Config),
) -> anyhow::Result<Arc<Session>> {
    let (session, _rx_event) = make_session_with_config_and_rx(mutator).await?;
    Ok(session)
}

async fn load_latest_config_for_session(session: &Session) -> Config {
    let config = session.get_config().await;
    ConfigBuilder::default()
        .codex_home(config.codex_home.to_path_buf())
        .fallback_cwd(Some(config.cwd.to_path_buf()))
        .build()
        .await
        .expect("load latest config for session")
}

async fn make_session_with_config_and_rx(
    mutator: impl FnOnce(&mut Config),
) -> anyhow::Result<(Arc<Session>, async_channel::Receiver<Event>)> {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    make_session_with_config_home_and_agent_control_and_rx(
        codex_home.path(),
        AgentControl::default(),
        mutator,
    )
    .await
}

async fn make_session_with_config_home_and_agent_control_and_rx(
    codex_home: &Path,
    agent_control: AgentControl,
    mutator: impl FnOnce(&mut Config),
) -> anyhow::Result<(Arc<Session>, async_channel::Receiver<Event>)> {
    make_session_with_shared_plugin_runtime(
        codex_home,
        agent_control,
        mutator,
        /*plugin_runtime*/ None,
    )
    .await
}

/// Same fixture, but lets a test inject the shared plugin runtime so two
/// sessions can prove they see one process-wide cache.
async fn make_session_with_shared_plugin_runtime(
    codex_home: &Path,
    agent_control: AgentControl,
    mutator: impl FnOnce(&mut Config),
    plugin_runtime: Option<plugin_service_api::SharedPluginRuntime>,
) -> anyhow::Result<(Arc<Session>, async_channel::Receiver<Event>)> {
    let mut config = build_test_config(codex_home).await;
    mutator(&mut config);
    let config = Arc::new(config);
    let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("Test API Key"));
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort: config.model_reasoning_effort.clone(),
            developer_instructions: None,
        },
    };
    let default_environments = vec![TurnEnvironmentSelection {
        environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
        cwd: config.cwd.clone(),
    }];
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: default_environments,
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: SessionSource::Exec,
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };

    let (tx_event, rx_event) = async_channel::unbounded();
    let (agent_status_tx, _agent_status_rx) = watch::channel(AgentStatus::PendingInit);
    let plugins_manager = plugin_runtime.unwrap_or_else(|| {
        Arc::new(PluginsManager::new(config.codex_home.to_path_buf()))
            as plugin_service_api::SharedPluginRuntime
    });
    let skill_service = Arc::new(SkillService::new(
        config.codex_home.clone(),
        /*bundled_skills_enabled*/ true,
    ));
    let auth_runtime: auth_types::SharedAuthRuntime = auth_manager.clone();
    let provider_auth_manager = login::model_provider_auth_manager(Some(auth_manager));
    let model_provider_factory = crate::test_support::model_provider_factory_for_tests();
    let model_transport_state = Arc::new(model_service::ModelTransportStateRegistry::default());
    let model_service = build_test_model_service_with_transport_state(
        config.as_ref(),
        &session_configuration,
        provider_auth_manager.clone(),
        Arc::clone(&model_provider_factory),
        Arc::clone(&model_transport_state),
    );
    let command_service = Arc::new(command_service::CommandService::new());
    let mcp_service: Arc<dyn mcp_service::McpServiceApi> = Arc::new(
        mcp_service::McpService::new(Arc::new(approval_service::ApprovalService)),
    );
    let session = Session::new(
        session_configuration,
        Arc::clone(&config),
        "11111111-1111-4111-8111-111111111111".to_string(),
        auth_runtime,
        provider_auth_manager,
        model_transport_state,
        model_provider_factory,
        Arc::new(ExecPolicyManager::default()),
        Arc::new(crate::EmptyExecPolicyLoader),
        tx_event,
        agent_status_tx,
        InitialHistory::New,
        SessionSource::Exec,
        skill_service,
        plugins_manager,
        mcp_service,
        Arc::new(mcp_service::DefaultMcpAuthRuntime),
        Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        Arc::new(model_service::DefaultApiRuntimeFactory::default()),
        Arc::new(otel::OtelSessionTelemetryFactory),
        Arc::new(memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider),
        model_service,
        Arc::new(hooks::HooksRuntimeFactory),
        Arc::new(sandboxing_api::DisabledSandboxRuntime),
        Arc::new(network_proxy::DefaultNetworkProxyRuntimeFactory),
        command_service,
        Arc::new(extension_api::ExtensionRegistryBuilder::new().build()),
        agent_control,
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        /*analytics_events_client*/ None,
        thread_store_for_test_config(config.as_ref()),
        /*state_db*/ None,
        Arc::new(thread_store::DefaultLiveThreadFactory),
        rollout_trace::ThreadTraceContext::disabled(),
        /*attestation_provider*/ None,
        Arc::new(crate::ActiveEventSubscriptionTracker::default()),
        Arc::new(openai_files_api::DisabledOpenAiFileUploader),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeService),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        Arc::new(approval_service::ApprovalService),
        Arc::new(goal_service::GoalService),
        Arc::new(DisabledToolServiceForTests),
        crate::StartupPrewarmPolicy::Schedule,
        /*init_timings*/ None,
    )
    .await?;

    Ok((session, rx_event))
}

/// A brand-new session allocates a fresh thread id whose rollout is not written
/// until `record_initial_history`, so the session-init head read could only ever
/// come back empty. Pin that `Session::new` does not read it at all: a non-zero
/// count means a guaranteed-miss head scan crept back onto the new-session
/// critical path.
#[tokio::test]
async fn session_new_skips_stored_thread_head_read() -> anyhow::Result<()> {
    let store_id = format!("session-new-single-head-read-{}", uuid::Uuid::new_v4());
    let (session, _rx) = make_session_with_config_and_rx(|config| {
        config.experimental_thread_store = crate::config::ThreadStoreConfig::InMemory {
            id: store_id.clone(),
        };
    })
    .await?;
    drop(session);

    let calls = thread_store::InMemoryThreadStore::for_id(&store_id)
        .calls()
        .await;
    assert_eq!(
        calls.read_thread, 0,
        "new sessions must not read a stored thread head; the rollout is not \
         materialized yet, so the read can only scan for nothing; got {calls:?}"
    );
    Ok(())
}

/// Build the thread store a test session should use, honoring the config's
/// `experimental_thread_store` so a test can swap in an in-memory store and
/// inspect its call counts.
fn thread_store_for_test_config(config: &Config) -> Arc<dyn ThreadStore> {
    match &config.experimental_thread_store {
        crate::config::ThreadStoreConfig::Local => Arc::new(thread_store::LocalThreadStore::new(
            thread_store::LocalThreadStoreConfig::from_config(config),
            /*state_db*/ None,
        )),
        crate::config::ThreadStoreConfig::InMemory { id } => {
            thread_store::InMemoryThreadStore::for_id(id)
        }
    }
}

async fn make_session_with_history_source_and_agent_control_and_rx(
    initial_history: InitialHistory,
    session_source: SessionSource,
    agent_control: AgentControl,
) -> anyhow::Result<(Arc<Session>, async_channel::Receiver<Event>)> {
    make_session_with_history_source_agent_control_and_timings(
        initial_history,
        session_source,
        agent_control,
        /*init_timings*/ None,
    )
    .await
}

/// Same fixture, but lets the caller hand in the spawn timing sink so a test can
/// assert which sub-laps actually reach it.
async fn make_session_with_history_source_agent_control_and_timings(
    initial_history: InitialHistory,
    session_source: SessionSource,
    agent_control: AgentControl,
    init_timings: Option<&mut crate::session::codex_runtime::SessionInitTimings>,
) -> anyhow::Result<(Arc<Session>, async_channel::Receiver<Event>)> {
    let codex_home = tempfile::tempdir().expect("create temp dir");
    let mut config = build_test_config(codex_home.path()).await;
    config.ephemeral = true;
    let config = Arc::new(config);
    let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("Test API Key"));
    let model = get_model_offline_for_tests(config.model.as_deref());
    let model_info =
        construct_model_info_offline_for_tests(model.as_str(), &config.to_models_manager_config());
    let collaboration_mode = CollaborationMode {
        mode: ModeKind::Default,
        settings: Settings {
            model,
            reasoning_effort: config.model_reasoning_effort.clone(),
            developer_instructions: None,
        },
    };
    let default_environments = vec![TurnEnvironmentSelection {
        environment_id: exec_server_api::LOCAL_ENVIRONMENT_ID.to_string(),
        cwd: config.cwd.clone(),
    }];
    let session_configuration = SessionConfiguration {
        provider: config.model_provider.clone(),
        collaboration_mode,
        model_reasoning_summary: config.model_reasoning_summary,
        developer_instructions: config.developer_instructions.clone(),
        agent_role_description: None,
        agent_role_instructions: None,
        user_instructions: UserInstructionsAssembly::restored(
            config.user_instructions.clone(),
            None,
        ),
        service_tier: None,
        personality: config.personality,
        base_instructions: config
            .base_instructions
            .clone()
            .unwrap_or_else(|| model_info.get_model_instructions(config.personality)),
        compact_prompt: config.compact_prompt.clone(),
        approval_policy: config.permissions.approval_policy.clone(),
        approval_policy_is_session_override: false,
        approvals_reviewer: config.approvals_reviewer,
        permission_profile_state: config.permissions.permission_profile_state().clone(),
        permission_profile_is_session_override: false,
        windows_sandbox_level: WindowsSandboxLevel::from_config(&config),
        cwd: config.cwd.clone(),
        workspace_roots: config.workspace_roots.clone(),
        codex_home: config.codex_home.clone(),
        thread_name: None,
        environments: default_environments,
        original_config_do_not_use: Arc::clone(&config),
        metrics_service_name: None,
        terminal_type: "test-terminal".to_string(),
        app_server_client_name: None,
        app_server_client_version: None,
        session_source: session_source.clone(),
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        inherited_shell_snapshot: None,
        user_shell_override: None,
    };

    let (tx_event, rx_event) = async_channel::unbounded();
    let (agent_status_tx, _agent_status_rx) = watch::channel(AgentStatus::PendingInit);
    let plugins_manager = Arc::new(PluginsManager::new(config.codex_home.to_path_buf()));
    let skill_service = Arc::new(SkillService::new(
        config.codex_home.clone(),
        /*bundled_skills_enabled*/ true,
    ));
    let state_db =
        state::StateRuntime::init(config.sqlite_home.clone(), config.model_provider_id.clone())
            .await
            .expect("state db should initialize");

    let auth_runtime: auth_types::SharedAuthRuntime = auth_manager.clone();
    let provider_auth_manager = login::model_provider_auth_manager(Some(auth_manager));
    let model_provider_factory = crate::test_support::model_provider_factory_for_tests();
    let model_transport_state = Arc::new(model_service::ModelTransportStateRegistry::default());
    let model_service = build_test_model_service_with_transport_state(
        config.as_ref(),
        &session_configuration,
        provider_auth_manager.clone(),
        Arc::clone(&model_provider_factory),
        Arc::clone(&model_transport_state),
    );
    let command_service = Arc::new(command_service::CommandService::new());
    let mcp_service: Arc<dyn mcp_service::McpServiceApi> = Arc::new(
        mcp_service::McpService::new(Arc::new(approval_service::ApprovalService)),
    );
    let session = Session::new(
        session_configuration,
        Arc::clone(&config),
        "11111111-1111-4111-8111-111111111111".to_string(),
        auth_runtime,
        provider_auth_manager,
        model_transport_state,
        model_provider_factory,
        Arc::new(ExecPolicyManager::default()),
        Arc::new(crate::EmptyExecPolicyLoader),
        tx_event,
        agent_status_tx,
        initial_history,
        session_source,
        skill_service,
        plugins_manager,
        mcp_service,
        Arc::new(mcp_service::DefaultMcpAuthRuntime),
        Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        Arc::new(model_service::DefaultApiRuntimeFactory::default()),
        Arc::new(otel::OtelSessionTelemetryFactory),
        Arc::new(memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider),
        model_service,
        Arc::new(hooks_api::DisabledHookRuntimeFactory),
        Arc::new(sandboxing_api::DisabledSandboxRuntime),
        Arc::new(network_proxy::DefaultNetworkProxyRuntimeFactory),
        command_service,
        Arc::new(extension_api::ExtensionRegistryBuilder::new().build()),
        agent_control,
        Arc::new(exec_server::EnvironmentManager::default_for_tests()),
        /*analytics_events_client*/ None,
        Arc::new(thread_store::LocalThreadStore::new(
            thread_store::LocalThreadStoreConfig::from_config(config.as_ref()),
            Some(state_db.clone()),
        )),
        Some(state_db),
        Arc::new(thread_store::DefaultLiveThreadFactory),
        rollout_trace::ThreadTraceContext::disabled(),
        /*attestation_provider*/ None,
        Arc::new(crate::ActiveEventSubscriptionTracker::default()),
        Arc::new(openai_files_api::DisabledOpenAiFileUploader),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeService),
        Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        Arc::new(approval_service::ApprovalService),
        Arc::new(goal_service::GoalService),
        Arc::new(DisabledToolServiceForTests),
        crate::StartupPrewarmPolicy::Schedule,
        init_timings,
    )
    .await?;

    Ok((session, rx_event))
}

#[tokio::test]
async fn resumed_root_session_uses_thread_id_as_session_id() {
    let thread_id = ThreadId::new();
    let (session, rx_event) = make_session_with_history_source_and_agent_control_and_rx(
        InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: Vec::new(),
            rollout_path: None,
        }),
        SessionSource::Exec,
        AgentControl::default(),
    )
    .await
    .expect("resume should succeed");

    assert_eq!(session.thread_id(), thread_id);
    assert_eq!(session.session_id(), SessionId::from(thread_id));

    let event = rx_event.recv().await.expect("session configured event");
    let EventMsg::SessionConfigured(event) = event.msg else {
        panic!("expected session configured event");
    };
    assert_eq!(event.session_id, SessionId::from(thread_id));
    assert_eq!(event.thread_id, thread_id);
}

#[tokio::test]
async fn resumed_subagent_session_keeps_inherited_session_id() {
    let parent_thread_id = ThreadId::new();
    let parent_session_id = SessionId::from(parent_thread_id);
    let thread_id = ThreadId::new();
    let session_source = SessionSource::SubAgent(SubAgentSource::ThreadSpawn { agent_nickname: None, agent_role: None });
    let (session, rx_event) = make_session_with_history_source_and_agent_control_and_rx(
        InitialHistory::Resumed(ResumedHistory {
            conversation_id: thread_id,
            history: Vec::new(),
            rollout_path: None,
        }),
        session_source,
        AgentControl::default().with_session_id(parent_session_id),
    )
    .await
    .expect("resume should succeed");

    assert_eq!(session.thread_id(), thread_id);
    assert_eq!(session.session_id(), parent_session_id);

    let event = rx_event.recv().await.expect("session configured event");
    let EventMsg::SessionConfigured(event) = event.msg else {
        panic!("expected session configured event");
    };
    assert_eq!(event.session_id, parent_session_id);
    assert_eq!(event.thread_id, thread_id);
}

#[tokio::test]
async fn notify_request_permissions_response_ignores_unmatched_call_id() {
    let (session, _turn_context) = make_session_and_context().await;
    *session.active_turn.lock().await = Some(ActiveTurn::default());

    session
        .notify_request_permissions_response(
            "missing",
            protocol::request_permissions::RequestPermissionsResponse {
                permissions: RequestPermissionProfile {
                    network: Some(protocol::models::NetworkPermissions {
                        enabled: Some(true),
                    }),
                    ..RequestPermissionProfile::default()
                },
                scope: PermissionGrantScope::Turn,
                strict_auto_review: false,
            },
        )
        .await;

    assert_eq!(session.granted_turn_permissions().await, None);
}

#[tokio::test]
async fn record_granted_request_permissions_for_turn_uses_originating_turn() {
    let (session, _turn_context) = make_session_and_context().await;
    let originating_active_turn = ActiveTurn::default();
    let originating_turn_state = Arc::clone(&originating_active_turn.turn_state);
    *session.active_turn.lock().await = Some(originating_active_turn);

    let current_active_turn = ActiveTurn::default();
    let current_turn_state = Arc::clone(&current_active_turn.turn_state);
    *session.active_turn.lock().await = Some(current_active_turn);

    let requested_permissions = RequestPermissionProfile {
        network: Some(protocol::models::NetworkPermissions {
            enabled: Some(true),
        }),
        ..RequestPermissionProfile::default()
    };
    session
        .record_granted_request_permissions_for_turn(
            &protocol::request_permissions::RequestPermissionsResponse {
                permissions: requested_permissions.clone(),
                scope: PermissionGrantScope::Turn,
                strict_auto_review: false,
            },
            Some(&originating_turn_state),
        )
        .await;

    assert_eq!(
        originating_turn_state.lock().await.granted_permissions(),
        Some(requested_permissions.into())
    );
    assert_eq!(current_turn_state.lock().await.granted_permissions(), None);
    assert_eq!(session.granted_turn_permissions().await, None);
}

#[tokio::test]
async fn enable_strict_auto_review_for_turn_uses_originating_turn() {
    let (session, _turn_context) = make_session_and_context().await;
    let originating_active_turn = ActiveTurn::default();
    let originating_turn_state = Arc::clone(&originating_active_turn.turn_state);
    *session.active_turn.lock().await = Some(originating_active_turn);

    let requested_permissions = RequestPermissionProfile {
        network: Some(protocol::models::NetworkPermissions {
            enabled: Some(true),
        }),
        ..RequestPermissionProfile::default()
    };
    session
        .record_granted_request_permissions_for_turn(
            &protocol::request_permissions::RequestPermissionsResponse {
                permissions: requested_permissions.clone(),
                scope: PermissionGrantScope::Turn,
                strict_auto_review: true,
            },
            Some(&originating_turn_state),
        )
        .await;

    assert!(
        originating_turn_state
            .lock()
            .await
            .strict_auto_review_enabled()
    );
}

#[tokio::test]
async fn request_permissions_emits_event_when_granular_policy_allows_requests() {
    let (session, mut turn_context, rx) = make_session_and_context_with_rx().await;
    Arc::get_mut(&mut turn_context)
        .expect("single turn context ref")
        .approval_policy
        .set(AskForApproval::Granular(GranularApprovalConfig {
            sandbox_approval: true,
            rules: true,
            skill_approval: true,
            request_permissions: true,
            mcp_elicitations: true,
        }))
        .expect("test setup should allow updating approval policy");

    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    crate::session::tests::register_active_turn_for_test(&session, &turn_context).await;
    let call_id = "call-1".to_string();
    let expected_response = protocol::request_permissions::RequestPermissionsResponse {
        permissions: RequestPermissionProfile {
            network: Some(protocol::models::NetworkPermissions {
                enabled: Some(true),
            }),
            ..RequestPermissionProfile::default()
        },
        scope: PermissionGrantScope::Turn,
        strict_auto_review: false,
    };

    let handle = tokio::spawn({
        let session = Arc::clone(&session);
        let turn_context = Arc::clone(&turn_context);
        let call_id = call_id.clone();
        async move {
            session
                .request_permissions(
                    &turn_context,
                    call_id,
                    protocol::request_permissions::RequestPermissionsArgs {
                        reason: Some("need network".to_string()),
                        permissions: RequestPermissionProfile {
                            network: Some(protocol::models::NetworkPermissions {
                                enabled: Some(true),
                            }),
                            ..RequestPermissionProfile::default()
                        },
                    },
                    CancellationToken::new(),
                )
                .await
        }
    });

    let request_event = tokio::time::timeout(StdDuration::from_secs(1), rx.recv())
        .await
        .expect("request_permissions event timed out")
        .expect("request_permissions event missing");
    let EventMsg::RequestPermissions(request) = request_event.msg else {
        panic!("expected request_permissions event");
    };
    assert_eq!(request.call_id, call_id);
    #[allow(deprecated)]
    let turn_cwd = turn_context.cwd.clone();
    assert_eq!(request.cwd, Some(turn_cwd));

    session
        .notify_request_permissions_response(&request.call_id, expected_response.clone())
        .await;

    let response = tokio::time::timeout(StdDuration::from_secs(1), handle)
        .await
        .expect("request_permissions future timed out")
        .expect("request_permissions join error");

    assert_eq!(response, Some(expected_response));
}

#[tokio::test]
async fn request_permissions_response_materializes_session_cwd_grants_before_recording() {
    let (session, mut turn_context, rx) = make_session_and_context_with_rx().await;
    Arc::get_mut(&mut turn_context)
        .expect("single turn context ref")
        .approval_policy
        .set(AskForApproval::Granular(GranularApprovalConfig {
            sandbox_approval: true,
            rules: true,
            skill_approval: true,
            request_permissions: true,
            mcp_elicitations: true,
        }))
        .expect("test setup should allow updating approval policy");

    let session = Arc::new(session);
    let turn_context = Arc::new(turn_context);
    crate::session::tests::register_active_turn_for_test(&session, &turn_context).await;
    let call_id = "call-1".to_string();
    let requested_permissions = RequestPermissionProfile {
        file_system: Some(FileSystemPermissions {
            entries: vec![FileSystemSandboxEntry {
                path: FileSystemPath::Special {
                    value: FileSystemSpecialPath::project_roots(/*subpath*/ None),
                },
                access: FileSystemAccessMode::Write,
            }],
            glob_scan_max_depth: None,
        }),
        ..Default::default()
    };

    let handle = tokio::spawn({
        let session = Arc::clone(&session);
        let turn_context = Arc::clone(&turn_context);
        let call_id = call_id.clone();
        let requested_permissions = requested_permissions.clone();
        async move {
            session
                .request_permissions(
                    &turn_context,
                    call_id,
                    protocol::request_permissions::RequestPermissionsArgs {
                        reason: Some("need cwd write".to_string()),
                        permissions: requested_permissions,
                    },
                    CancellationToken::new(),
                )
                .await
        }
    });

    let request_event = tokio::time::timeout(StdDuration::from_secs(1), rx.recv())
        .await
        .expect("request_permissions event timed out")
        .expect("request_permissions event missing");
    let EventMsg::RequestPermissions(request) = request_event.msg else {
        panic!("expected request_permissions event");
    };
    let request_cwd = request.cwd.clone().expect("request cwd");

    session
        .notify_request_permissions_response(
            &request.call_id,
            protocol::request_permissions::RequestPermissionsResponse {
                permissions: request.permissions,
                scope: PermissionGrantScope::Session,
                strict_auto_review: false,
            },
        )
        .await;

    let expected_permissions = RequestPermissionProfile {
        file_system: Some(FileSystemPermissions::from_read_write_roots(
            /*read*/ None,
            Some(vec![request_cwd]),
        )),
        ..Default::default()
    };
    let expected_response = protocol::request_permissions::RequestPermissionsResponse {
        permissions: expected_permissions.clone(),
        scope: PermissionGrantScope::Session,
        strict_auto_review: false,
    };

    let response = tokio::time::timeout(StdDuration::from_secs(1), handle)
        .await
        .expect("request_permissions future timed out")
        .expect("request_permissions join error");

    assert_eq!(response, Some(expected_response));
    assert_eq!(
        session.granted_session_permissions().await,
        Some(expected_permissions.into())
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_metadata_skip_hooks_policy_publishes_settings_without_rebuilding_hooks() {
    let (session, turn_context) = make_session_and_context().await;
    let config = (*turn_context.config).clone();
    let before_hooks = session.hooks();

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Skip,
        )
        .await
        .expect("read-only resume metadata applies");

    // The read-only policy must leave the published hook runtime untouched so a
    // later turn admission still owns the rebuild.
    assert!(
        Arc::ptr_eq(&before_hooks, &session.hooks()),
        "Skip must not republish the hook runtime"
    );
    // Settings still commit, so the session is never left "assigned but
    // uncommitted" and the next turn build can publish immediately.
    {
        let state = session.state.lock().await;
        assert_eq!(
            state.settings_commit_revision, state.settings_revision,
            "Skip must commit the settings assignment"
        );
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plugin_config_version_skips_cache_clear_only_when_unchanged() {
    let codex_home = tempfile::tempdir().expect("codex home");
    let config_path = codex_home.path().join(crate::config::CONFIG_TOML_FILE);

    std::fs::write(
        &config_path,
        "[plugins.\"sample@test\"]\nenabled = true\n",
    )
    .expect("write config");
    let first_config = build_test_config(codex_home.path()).await;
    let first_input = first_config.plugins_config_input();
    let last_version = std::sync::Mutex::new(None);

    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &first_input),
        "the first observation must record the baseline without clearing: the \
         shared cache may already hold a valid outcome for this version"
    );
    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &first_input),
        "an unchanged plugin config version must keep the cache"
    );

    // A real config-layer change (plugin enablement) yields a new version.
    std::fs::write(
        &config_path,
        "[plugins.\"sample@test\"]\nenabled = false\n",
    )
    .expect("rewrite config");
    let changed_config = build_test_config(codex_home.path()).await;
    let changed_input = changed_config.plugins_config_input();
    assert!(
        crate::session::plugin_config_changed_since_last_load(&last_version, &changed_input),
        "a changed plugin config version must invalidate the cache"
    );
    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &changed_input),
        "the new version is recorded, so a repeat of it keeps the cache"
    );

    // Toggling `plugin_hooks` today changes the raw config layer, so it both
    // flips the parsed boolean and changes the version the helper compares.
    std::fs::write(
        &config_path,
        "[features]\nplugin_hooks = false\n\n[plugins.\"sample@test\"]\nenabled = false\n",
    )
    .expect("rewrite config with hooks disabled");
    let hooks_disabled_config = build_test_config(codex_home.path()).await;
    let hooks_disabled_input = hooks_disabled_config.plugins_config_input();
    assert!(
        !hooks_disabled_input.plugin_hooks_enabled,
        "sanity: `plugin_hooks = false` must reach the parsed flag"
    );
    assert!(
        crate::session::plugin_config_changed_since_last_load(&last_version, &hooks_disabled_input),
        "toggling plugin_hooks must change the plugin config version"
    );
}

/// The helper compares the config version only, matching what it can observe.
///
/// `plugins_for_config` keys its cache on `(config_version, plugin_hooks_enabled)`
/// and `plugin_hook_sources_for_config` returns empty when hooks are disabled,
/// so a differing flag alone can never serve stale hooks. This test pins that
/// the helper intentionally ignores the flag instead of pretending to cover it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plugin_cache_clear_is_keyed_on_the_config_version_only() {
    let codex_home = tempfile::tempdir().expect("codex home");
    std::fs::write(
        codex_home.path().join(crate::config::CONFIG_TOML_FILE),
        "[plugins.\"sample@test\"]\nenabled = true\n",
    )
    .expect("write config");
    let config = build_test_config(codex_home.path()).await;
    let mut hooks_enabled = config.plugins_config_input();
    hooks_enabled.plugin_hooks_enabled = true;
    let mut hooks_disabled = hooks_enabled.clone();
    hooks_disabled.plugin_hooks_enabled = false;

    let last_version = std::sync::Mutex::new(None);
    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &hooks_enabled),
        "first observation records the baseline without clearing the shared cache"
    );
    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &hooks_disabled),
        "an identical config layer is not invalidated by the flag alone; \
         plugins_for_config still filters on the flag itself"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn skill_config_version_skips_cache_clear_only_when_unchanged() {
    let codex_home = tempfile::tempdir().expect("codex home");
    let config_path = codex_home.path().join(crate::config::CONFIG_TOML_FILE);

    std::fs::write(&config_path, "[[skills.config]]\nname = \"sample\"\nenabled = false\n")
        .expect("write config");
    let first_config = build_test_config(codex_home.path()).await;
    let first_stack = config_service::skill_config_layer_stack_from_config_layer_stack(
        &first_config.config_layer_stack,
    );
    let last_version = std::sync::Mutex::new(None);

    assert!(
        !crate::session::skill_config_changed_since_last_load(&last_version, &first_stack),
        "the first observation must record the baseline without clearing: the \
         shared cache may already hold a valid scan for this version"
    );
    let recorded = config_service::version_for_toml(&first_stack.effective_config());
    let last_version_now = last_version.lock().unwrap().clone();
    assert_eq!(
        last_version_now.as_deref(),
        Some(recorded.as_str()),
        "the first observation must record the version so later changes are detected"
    );
    assert!(
        !crate::session::skill_config_changed_since_last_load(&last_version, &first_stack),
        "an unchanged skill config version must keep the cache"
    );

    std::fs::write(&config_path, "[[skills.config]]\nname = \"sample\"\nenabled = true\n")
        .expect("rewrite config");
    let changed_config = build_test_config(codex_home.path()).await;
    let changed_stack = config_service::skill_config_layer_stack_from_config_layer_stack(
        &changed_config.config_layer_stack,
    );
    assert!(
        crate::session::skill_config_changed_since_last_load(&last_version, &changed_stack),
        "a changed skill config version must invalidate the cache"
    );
    assert!(
        !crate::session::skill_config_changed_since_last_load(&last_version, &changed_stack),
        "the new version is recorded, so a repeat of it keeps the cache"
    );

    // `[skills]` bundled enablement lives in the same effective config, so
    // toggling it must also yield a new version.
    std::fs::write(
        &config_path,
        "[skills.bundled]\nenabled = false\n\n\
         [[skills.config]]\nname = \"sample\"\nenabled = true\n",
    )
    .expect("rewrite config with bundled skills disabled");
    let bundled_config = build_test_config(codex_home.path()).await;
    let bundled_stack = config_service::skill_config_layer_stack_from_config_layer_stack(
        &bundled_config.config_layer_stack,
    );
    assert!(
        crate::session::skill_config_changed_since_last_load(&last_version, &bundled_stack),
        "toggling bundled skills must change the skill config version"
    );
}

/// Turn admission must keep a still-valid skills cache instead of rescanning
/// every skill root on each turn.
///
/// The regression: an unconditional `clear_cache()` in the resume rebuild made
/// the second admission drop the cached outcome, so an edited `SKILL.md` was
/// immediately visible even without any config change. With the version gate,
/// later admissions keep the cache and the stale body stays until an explicit
/// invalidation (or a config change) clears it.
///
/// The load input uses an isolated skill stack plus one explicit plugin root so
/// the cache key is deterministic and independent of other tests' shared skill
/// roots (the config-derived roots can churn under parallel execution, which
/// would legitimately change the key and mask a real clear).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_rebuild_keeps_skill_cache_when_config_is_unchanged() {
    let codex_home = tempfile::tempdir().expect("codex home");
    let skill_dir = codex_home.path().join("skills").join("cached");
    std::fs::create_dir_all(&skill_dir).expect("create skill dir");
    let skill_path = skill_dir.join("SKILL.md");
    let write_skill = |description: &str| {
        std::fs::write(
            &skill_path,
            format!("---\nname: cached-skill\ndescription: {description}\n---\n\n# Body\n"),
        )
        .expect("write skill");
    };
    write_skill("first");

    let (session, _rx_event) = make_session_with_config_home_and_agent_control_and_rx(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
    )
    .await
    .expect("build session");
    let config = (*session.get_config().await).clone();

    let skills_input = skill_service_api::SkillsLoadInput::new(
        config.cwd.clone(),
        vec![plugin_service_api::PluginSkillRoot {
            path: codex_home
                .path()
                .join("skills")
                .abs(),
            plugin_id: "cached@test".to_string(),
        }],
        skill_service_api::SkillConfigLayerStack::new(Vec::new()),
        /*bundled_skills_enabled*/ false,
    );
    // The loader canonicalizes skill paths (on macOS `/var/...` resolves to
    // `/private/var/...`), so compare against the canonical path.
    let canonical_skill_path = utils_absolute_path::AbsolutePathBuf::try_from(
        skill_path.canonicalize().expect("canonical skill path"),
    )
    .expect("absolute skill path");

    async fn load_description(
        session: &Session,
        input: &skill_service_api::SkillsLoadInput,
        skill_path: &utils_absolute_path::AbsolutePathBuf,
    ) -> String {
        let outcome = session
            .services
            .skill_service
            .skills_for_config(
                input,
                Some(std::sync::Arc::clone(&file_system::LOCAL_FS)),
            )
            .await;
        outcome
            .skills
            .iter()
            .find(|skill| &skill.path_to_skills_md == skill_path)
            .map(|skill| skill.description.clone())
            .unwrap_or_else(|| {
                panic!(
                    "cached skill must be discovered; want={skill_path:?} errors={:?}",
                    outcome.errors
                )
            })
    }

    // Warm the shared cache before the first admission, as a prior session in
    // the same process would. Then edit the body; the first admission must
    // record the version but NOT clear, so the warm scan survives.
    assert_eq!(
        load_description(&session, &skills_input, &canonical_skill_path).await,
        "first"
    );
    write_skill("edited-before-admission");

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("first admission applies");
    assert_eq!(
        load_description(&session, &skills_input, &canonical_skill_path).await,
        "first",
        "the first admission must not clear a still-valid shared scan"
    );

    // Second admission with an unchanged skill config must keep the cache.
    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("second admission applies");

    // Edit after admission, then admit again: the unchanged config must not
    // clear the cache, so the edit stays invisible until an explicit clear.
    write_skill("second");
    assert_eq!(
        load_description(&session, &skills_input, &canonical_skill_path).await,
        "first",
        "an unchanged config must keep the cached skill outcome"
    );
    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("third admission applies");
    assert_eq!(
        load_description(&session, &skills_input, &canonical_skill_path).await,
        "first",
        "a later admission with an unchanged config must not observe the edit"
    );

    // Explicit invalidation still makes the edit visible.
    session.services.skill_service.clear_cache();
    assert_eq!(
        load_description(&session, &skills_input, &canonical_skill_path).await,
        "second"
    );
}

#[test]
fn resume_apply_phase_fields_report_every_measured_phase() {
    use std::time::Duration;

    let timings = crate::session::ResumeApplyTimings {
        total: Duration::from_millis(100),
        instr: Duration::from_micros(1_500),
        settings_lock_wait: Duration::from_micros(2_500),
        state_block: Duration::from_millis(3),
        state_lock_wait: Duration::from_micros(3_500),
        emit: Duration::from_micros(4_500),
        shell: Duration::from_micros(5_500),
        skill_clear: Duration::from_micros(6_500),
        plugin_clear: Duration::from_micros(7_500),
        build_hooks: Duration::from_millis(8),
        build_hooks_plugin_sources: Duration::from_micros(7_000),
        build_hooks_runtime_create: Duration::from_micros(1_000),
        final_state_lock_wait: Duration::from_micros(8_500),
        sync_mcp: Duration::from_millis(9),
        mcp_state_lock_wait: Duration::from_micros(9_500),
        mcp_read_wait: Duration::from_micros(10_500),
        bump: Duration::from_micros(11_500),
    };
    assert_eq!(
        crate::session::resume_apply_phase_fields(timings),
        [
            ("instr_ms", 1.5),
            ("settings_lock_ms", 2.5),
            ("state_block_ms", 3.0),
            ("state_lock_ms", 3.5),
            ("emit_ms", 4.5),
            ("shell_ms", 5.5),
            ("skill_clear_ms", 6.5),
            ("plugin_clear_ms", 7.5),
            ("build_hooks_ms", 8.0),
            ("build_hooks_plugin_sources_ms", 7.0),
            ("build_hooks_runtime_create_ms", 1.0),
            ("final_state_lock_ms", 8.5),
            ("sync_mcp_ms", 9.0),
            ("bump_ms", 11.5),
        ],
        "every named phase must be reported, in milliseconds"
    );
    // `state_block` contains `state_lock_wait` and `sync_mcp` contains the MCP
    // waits, so the derived remainder must not double-count the nested waits.
    assert_eq!(
        crate::session::resume_apply_other(timings),
        Duration::from_micros(32_000),
        "other must be total minus the sequential sibling phases only"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[expect(clippy::await_holding_invalid_type, reason = "test deliberately holds the lock across the await to exercise concurrent behaviour")]
async fn mcp_policy_sync_measures_time_spent_waiting_for_the_manager_lock() {
    let (session, _turn_context) = make_session_and_context().await;

    // Simulate an MCP startup/refresh holding the write lock across awaits.
    let manager = Arc::clone(&session.services.mcp_connection_manager);
    let held = manager.write().await;
    let syncing = tokio::spawn({
        let session = Arc::new(session);
        async move {
            session.sync_mcp_policy_for_committed_settings().await
        }
    });
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    drop(held);

    let waits = tokio::time::timeout(std::time::Duration::from_secs(5), syncing)
        .await
        .expect("sync must finish once the write lock is released")
        .expect("sync task joins");
    assert!(
        waits.mcp_read_wait >= std::time::Duration::from_millis(40),
        "a blocked manager read must be measured, got {:?}",
        waits.mcp_read_wait
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn resume_metadata_rebuild_hooks_policy_republishes_hook_runtime() {
    let (session, turn_context) = make_session_and_context().await;
    let config = (*turn_context.config).clone();
    let before_hooks = session.hooks();

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("turn resume metadata applies");

    // Turn admission consumes the hook runtime, so it must always get a freshly
    // built one rather than the stale read-time instance.
    assert!(
        !Arc::ptr_eq(&before_hooks, &session.hooks()),
        "Rebuild must republish the hook runtime"
    );
    {
        let state = session.state.lock().await;
        assert_eq!(state.settings_commit_revision, state.settings_revision);
    }
}

/// Shared, counting plugin runtime used by the cache-scope tests below.
///
/// It mirrors `PluginsManager` on the surface the warm path uses:
/// `plugin_hook_sources_for_config` returns the cached sources for the current
/// `(config_version, plugin_hooks_enabled)` key and counts a real load on a
/// miss, while `clear_cache()` drops the cache and is counted.
struct CountingPluginRuntime {
    root: utils_absolute_path::AbsolutePathBuf,
    loads: std::sync::atomic::AtomicUsize,
    clears: std::sync::atomic::AtomicUsize,
    cached: std::sync::Mutex<Option<String>>,
}

impl CountingPluginRuntime {
    fn new(root: std::path::PathBuf) -> Self {
        Self {
            root: utils_absolute_path::AbsolutePathBuf::try_from(root)
                .expect("absolute plugin root"),
            loads: std::sync::atomic::AtomicUsize::new(0),
            clears: std::sync::atomic::AtomicUsize::new(0),
            cached: std::sync::Mutex::new(None),
        }
    }

    fn loads(&self) -> usize {
        self.loads.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn clears(&self) -> usize {
        self.clears.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn key(config: &plugin_service_api::PluginsConfigInput) -> String {
        format!(
            "{}:{}",
            config_service::version_for_toml(&config.config_layer_stack.effective_config()),
            config.plugin_hooks_enabled
        )
    }
}

impl plugin_service_api::PluginRuntime for CountingPluginRuntime {
    fn plugins_for_config<'a>(
        &'a self,
        _config: &'a plugin_service_api::PluginsConfigInput,
    ) -> plugin_service_api::PluginRuntimeFuture<'a, plugin_service_api::PluginLoadOutcome> {
        Box::pin(async { plugin_service_api::PluginLoadOutcome::default() })
    }

    fn is_configured_plugin_installed(
        &self,
        _config: &plugin_service_api::PluginsConfigInput,
        _plugin_id: &str,
    ) -> bool {
        true
    }

    fn list_tool_suggest_discoverable_plugins<'a>(
        &'a self,
        _config: &'a plugin_service_api::PluginsConfigInput,
        _configured_plugin_ids: &'a std::collections::HashSet<String>,
        _disabled_plugin_ids: &'a std::collections::HashSet<String>,
    ) -> plugin_service_api::PluginRuntimeFuture<
        'a,
        Result<Vec<plugin_service_api::ToolSuggestDiscoverablePlugin>, String>,
    > {
        Box::pin(async { Ok(Vec::new()) })
    }

    fn clear_cache(&self) {
        self.clears.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *self
            .cached
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// Cache keyed exactly like `PluginsManager`: `(config_version,
    /// plugin_hooks_enabled)`. A hit is free; a miss is a counted cold load.
    fn plugin_hook_sources_for_config<'a>(
        &'a self,
        config: &'a plugin_service_api::PluginsConfigInput,
        plugin_hooks_enabled: bool,
    ) -> plugin_service_api::PluginRuntimeFuture<
        'a,
        (
            Vec<plugin_service_api::PluginHookSource>,
            Vec<String>,
        ),
    > {
        let key = Self::key(config);
        let mut cached = self
            .cached
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cached.as_deref() != Some(key.as_str()) {
            self.loads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            *cached = Some(key);
        }
        if !plugin_hooks_enabled {
            return Box::pin(async { (Vec::new(), Vec::new()) });
        }
        let root = self.root.clone();
        Box::pin(async move {
            let source = plugin_service_api::PluginHookSource {
                plugin_id: plugin_service_api::PluginId::parse("sample@test")
                    .expect("valid plugin id"),
                plugin_root: root.clone(),
                plugin_data_root: root.clone(),
                source_path: root,
                source_relative_path: "hooks.json".to_string(),
                hooks: Default::default(),
            };
            (vec![source], Vec::new())
        })
    }
}

/// The regression: `plugin_cache_config_version` is per session, but the plugin
/// cache is shared process-wide, so a fresh session's first warm turn used to
/// treat "no previous version" as a change and wipe another session's cache.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_warm_turn_does_not_clear_a_shared_plugin_cache() -> anyhow::Result<()> {
    let codex_home = tempfile::tempdir().expect("codex home");
    let runtime = Arc::new(CountingPluginRuntime::new(codex_home.path().to_path_buf()));
    let shared: plugin_service_api::SharedPluginRuntime = runtime.clone();

    let (session, _rx) = make_session_with_shared_plugin_runtime(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
        Some(shared.clone()),
    )
    .await?;
    let config = (*session.get_config().await).clone();
    let plugins_input = config.plugins_config_input();

    // Warm the shared cache as a prior session in this process would.
    let (warm_sources, _) = runtime
        .plugin_hook_sources_for_config(&plugins_input, true)
        .await;
    assert_eq!(runtime.loads(), 1, "warm-up performs exactly one cold load");
    assert!(!warm_sources.is_empty());

    // The fresh session's first warm turn must record the baseline only.
    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("first admission applies");

    assert_eq!(runtime.clears(), 0, "first observation must not clear the shared cache");
    let (after_sources, _) = runtime
        .plugin_hook_sources_for_config(&plugins_input, true)
        .await;
    assert_eq!(runtime.loads(), 1, "hook sources must still come from the warm cache");
    assert_eq!(after_sources, warm_sources, "hook sources stay correct");
    Ok(())
}

/// A real version change must still invalidate.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_changed_plugin_config_version_still_clears_the_cache() -> anyhow::Result<()> {
    let codex_home = tempfile::tempdir().expect("codex home");
    let runtime = Arc::new(CountingPluginRuntime::new(codex_home.path().to_path_buf()));
    let shared: plugin_service_api::SharedPluginRuntime = runtime.clone();

    let (session, _rx) = make_session_with_shared_plugin_runtime(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
        Some(shared),
    )
    .await?;
    let config = (*session.get_config().await).clone();
    let plugins_input = config.plugins_config_input();

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("first admission applies");
    let (_, _) = runtime
        .plugin_hook_sources_for_config(&plugins_input, true)
        .await;
    let loads_before = runtime.loads();

    // Change the effective plugin config on disk, then admit again.
    std::fs::write(
        codex_home.path().join(crate::config::CONFIG_TOML_FILE),
        "[plugins.\"changed@test\"]\nenabled = true\n",
    )
    .expect("rewrite config");
    let changed = build_test_config(codex_home.path()).await;
    assert_ne!(
        CountingPluginRuntime::key(&changed.plugins_config_input()),
        CountingPluginRuntime::key(&plugins_input),
        "sanity: the rewrite must yield a different plugin config version"
    );

    session
        .apply_persisted_resume_metadata(
            changed.clone(),
            changed.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("second admission applies");

    assert_eq!(runtime.clears(), 1, "a real version change must clear the cache");
    let _ = runtime
        .plugin_hook_sources_for_config(&changed.plugins_config_input(), true)
        .await;
    assert_eq!(
        runtime.loads(),
        loads_before + 1,
        "the changed version must be loaded again"
    );
    Ok(())
}

/// First observation records the baseline, so the next change is detected.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn first_observation_records_the_plugin_baseline() {
    let codex_home = tempfile::tempdir().expect("codex home");
    std::fs::write(
        codex_home.path().join(crate::config::CONFIG_TOML_FILE),
        "[plugins.\"sample@test\"]\nenabled = true\n",
    )
    .expect("write config");
    let first = build_test_config(codex_home.path()).await.plugins_config_input();
    let last_version = std::sync::Mutex::new(None);

    assert!(
        !crate::session::plugin_config_changed_since_last_load(&last_version, &first),
        "first observation must not clear"
    );
    let recorded = last_version.lock().unwrap().clone();
    assert_eq!(
        recorded.as_deref(),
        Some(
            config_service::version_for_toml(&first.config_layer_stack.effective_config())
                .as_str()
        ),
        "first observation must still record the baseline"
    );

    std::fs::write(
        codex_home.path().join(crate::config::CONFIG_TOML_FILE),
        "[plugins.\"sample@test\"]\nenabled = false\n",
    )
    .expect("rewrite config");
    let changed = build_test_config(codex_home.path())
        .await
        .plugins_config_input();
    assert!(
        crate::session::plugin_config_changed_since_last_load(&last_version, &changed),
        "the next real change must be detected, not misread as a first observation"
    );
}

/// Two sessions alternate on one shared runtime: A warms, B's first turn keeps
/// the cache, and A's second turn still hits it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_sessions_share_one_plugin_cache_across_first_turns() -> anyhow::Result<()> {
    let codex_home = tempfile::tempdir().expect("codex home");
    let runtime = Arc::new(CountingPluginRuntime::new(codex_home.path().to_path_buf()));
    let shared: plugin_service_api::SharedPluginRuntime = runtime.clone();

    let (session_a, _rx_a) = make_session_with_shared_plugin_runtime(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
        Some(shared.clone()),
    )
    .await?;
    let (session_b, _rx_b) = make_session_with_shared_plugin_runtime(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
        Some(shared),
    )
    .await?;

    let config = (*session_a.get_config().await).clone();
    let plugins_input = config.plugins_config_input();

    // A warms the cache and consumes it on its first turn.
    session_a
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("A first admission applies");
    let (_, _) = runtime
        .plugin_hook_sources_for_config(&plugins_input, true)
        .await;
    let loads_after_a = runtime.loads();

    // B's first turn must not clear what A filled.
    session_b
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("B first admission applies");
    assert_eq!(runtime.clears(), 0, "B's first turn must not clear the shared cache");

    // A's second turn still hits the cache.
    session_a
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("A second admission applies");
    let (_, _) = runtime
        .plugin_hook_sources_for_config(&plugins_input, true)
        .await;
    assert_eq!(
        runtime.loads(),
        loads_after_a,
        "A's second turn must still be served from the warm cache"
    );
    Ok(())
}

/// An explicit `clear_cache()` already invalidated the shared cache, so the
/// next warm admission at the same version must not clear again. The baseline
/// is only advanced by admissions, and explicit invalidation does not rely on
/// it (see `plugin_cache_config_version`'s doc comment).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_explicit_clear_is_not_repeated_by_the_next_admission() -> anyhow::Result<()> {
    let codex_home = tempfile::tempdir().expect("codex home");
    let runtime = Arc::new(CountingPluginRuntime::new(codex_home.path().to_path_buf()));
    let shared: plugin_service_api::SharedPluginRuntime = runtime.clone();

    let (session, _rx) = make_session_with_shared_plugin_runtime(
        codex_home.path(),
        AgentControl::default(),
        |_config| {},
        Some(shared),
    )
    .await?;
    let config = (*session.get_config().await).clone();

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("first admission applies");
    assert_eq!(runtime.clears(), 0, "first observation must not clear");

    // An explicit invalidation (install/config handler path) clears directly.
    shared_clear(&runtime);
    assert_eq!(runtime.clears(), 1, "sanity: the explicit clear ran");

    session
        .apply_persisted_resume_metadata(
            config.clone(),
            config.cwd.clone(),
            None,
            None,
            None,
            thread_service_api::LiveThreadHooksPolicy::Rebuild,
        )
        .await
        .expect("second admission applies");
    assert_eq!(
        runtime.clears(),
        1,
        "an already-cleared cache must not be cleared again for an unchanged version"
    );
    Ok(())
}

fn shared_clear(runtime: &CountingPluginRuntime) {
    plugin_service_api::PluginRuntime::clear_cache(runtime);
}

/// Guards the `initial_context` decomposition: the six sub-laps recorded in
/// `record_initial_context_and_set_reference_context_item_timed` must all be
/// set when tracing is on, and together with `initial_context_build` must not
/// exceed `initial_context` (they tile the call in order). This pins the
/// structural invariant the measurement relied on, without asserting wall
/// clock times (CI is noisy). The laps explain the black box between
/// `initial_context_build` and the end of the call; a regression that stops
/// timing one segment or double-counts work trips this.
#[tokio::test]
async fn initial_context_sub_laps_tile_the_measured_call() {
    let (mut session, _turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let tc = session
        .new_default_turn_with_sub_id("decompose-initial-context".into())
        .await;
    let mut timings = crate::session::codex_runtime::SessionInitTimings::default();
    session
        .record_initial_context_and_set_reference_context_item_timed(tc.as_ref(), Some(&mut timings))
        .await;

    let build = timings.initial_context_build.expect("build lap must be set");
    let total = timings.initial_context.expect("initial_context lap must be set");
    let laps = [
        ("display_clone", timings.initial_context_display_clone),
        ("turn_item", timings.initial_context_turn_item),
        ("record_items", timings.initial_context_record_items),
        ("persist", timings.initial_context_persist),
        ("deliver", timings.initial_context_deliver),
        ("set_reference", timings.initial_context_set_reference),
    ];
    let mut sum = build;
    for (name, lap) in laps {
        let lap = lap.unwrap_or_else(|| panic!("{name} lap must be set when tracing is on"));
        sum += lap;
    }
    // The laps tile the whole call, so their sum cannot exceed the parent by
    // more than timer noise. A missing/duplicated lap breaks this.
    assert!(
        sum <= total + std::time::Duration::from_millis(1),
        "build + six sub-laps ({sum:?}) must not exceed initial_context ({total:?})"
    );
}

/// With tracing off (`timings = None`), the call must record no laps and read
/// no clock. This is the zero-cost guarantee for a normal install.
#[tokio::test]
async fn initial_context_untimed_path_records_nothing() {
    let (mut session, _turn_context) = make_session_and_context().await;
    attach_thread_persistence(&mut session).await;
    let tc = session
        .new_default_turn_with_sub_id("untimed-initial-context".into())
        .await;
    // `None` sink: must run the same logic and complete without any timing.
    session
        .record_initial_context_and_set_reference_context_item_timed(tc.as_ref(), None)
        .await;
}

/// Real New-thread path: git must be collected exactly once across create +
/// the first `session_meta` write, and the JSONL `session_meta` must still carry
/// the git snapshot (SQLite-rebuild safety). Before the fix, `LiveThread::create`
/// (`for_create`) and the recorder's first `write_session_meta` each collected
/// git, so this asserts 2 -> 1 on the actual session flow.
#[tokio::test]
async fn new_thread_collects_git_once_on_real_create_path() {
    // A throwaway git repo used as codex_home, so the session cwd (defaulted to
    // codex_home) is a real git repository and `collect_git_info` does real work.
    let repo_home = tempfile::tempdir().expect("repo home");
    let run = |args: &[&str]| {
        let status = std::process::Command::new("git")
            .args(args)
            .current_dir(repo_home.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .expect("spawn git");
        assert!(status.success(), "git {args:?} failed");
    };
    run(&["init", "-q"]);
    run(&[
        "-c",
        "user.email=t@t",
        "-c",
        "user.name=t",
        "commit",
        "-q",
        "--allow-empty",
        "-m",
        "init",
    ]);

    let (mut session, _turn_context) = make_session_and_context_in_home(repo_home.path()).await;

    git_info::counter::reset_collect_git_info_call_count(repo_home.path());
    // Attaching persistence calls `LiveThread::create` (collects git once and
    // seeds the recorder), then materializes + flushes the rollout, which writes
    // the first `session_meta` (must reuse the seeded snapshot).
    let rollout_path = attach_thread_persistence(&mut session).await;

    let calls = git_info::counter::collect_git_info_call_count(repo_home.path());
    assert_eq!(
        calls, 1,
        "git must be collected exactly once on the real create path, got {calls}"
    );

    // The JSONL session_meta must still carry git (rebuild-from-rollout safety).
    let (items, _, _) = rollout::RolloutRecorder::load_rollout_items(rollout_path.as_path())
        .await
        .expect("load rollout items");
    let git = items
        .into_iter()
        .find_map(|item| match item {
            protocol::protocol::RolloutItem::SessionMeta(line) => Some(line.git),
            _ => None,
        })
        .flatten()
        .expect("jsonl session_meta must carry git on a git cwd");
    assert!(git.commit_hash.is_some(), "jsonl git commit sha should be set");
    assert!(git.branch.is_some(), "jsonl git branch should be set");
}

/// MCP idle release is off by default: the session must not build a release
/// policy (so the scan never releases anything). Any non-zero per-server
/// override re-enables it, and that server keeps its own threshold while the
/// rest fall back to the (zero) default.
#[tokio::test]
async fn mcp_idle_release_policy_from_config_is_none_by_default_and_some_when_enabled() {
    let (session, _rx_event) = make_session_with_config_and_rx(|_config| {}).await.unwrap();
    let config = session.get_config().await;
    assert_eq!(config.mcp_idle_release_sec, 0);
    assert!(
        session
            .mcp_idle_release_policy_from_config(config.as_ref())
            .is_none(),
        "the shipped default must not build an idle-release policy"
    );

    let (session, _rx_event) = make_session_with_config_and_rx(|config| {
        config.mcp_idle_release_sec_by_server =
            std::collections::BTreeMap::from([("rea".to_string(), 300)]);
    })
    .await
    .unwrap();
    let config = session.get_config().await;
    let (policy, scan_interval) = session
        .mcp_idle_release_policy_from_config(config.as_ref())
        .expect("a non-zero per-server override must enable idle release");
    assert_eq!(policy.default_threshold, StdDuration::ZERO);
    assert_eq!(policy.threshold_for("rea"), StdDuration::from_secs(300));
    assert_eq!(policy.threshold_for("other"), StdDuration::ZERO);
    assert_eq!(
        scan_interval,
        StdDuration::from_secs(config.mcp_idle_scan_sec)
    );
}
