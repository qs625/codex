    use super::*;
    use crate::CHANNEL_CAPACITY;
    use crate::outgoing_message::ConnectionId;
    use crate::outgoing_message::OutgoingEnvelope;
    use crate::outgoing_message::OutgoingMessage;
    use crate::outgoing_message::OutgoingMessageSender;
    use anyhow::Result;
    use anyhow::anyhow;
    use anyhow::bail;
    use app_server_protocol::AutoReviewDecisionSource;
    use app_server_protocol::GuardianApprovalReviewStatus;
    use app_server_protocol::JSONRPCErrorError;
    use app_server_protocol::TurnPlanStepStatus;
    use chrono::Utc;
    use codex_login::CodexAuth;
    use codex_utils_absolute_path::test_support::PathBufExt;
    use codex_utils_absolute_path::test_support::test_path_buf;
    use core_test_support::load_default_config_for_test;
    use protocol::items::HookPromptFragment;
    use protocol::items::build_hook_prompt_message;
    use protocol::models::FileSystemPermissions as CoreFileSystemPermissions;
    use protocol::models::NetworkPermissions as CoreNetworkPermissions;
    use protocol::permissions::FileSystemAccessMode;
    use protocol::permissions::FileSystemPath;
    use protocol::permissions::FileSystemSandboxEntry;
    use protocol::permissions::FileSystemSpecialPath;
    use protocol::plan_tool::PlanItemArg;
    use protocol::plan_tool::StepStatus;
    use protocol::protocol::AgentMessageEvent;
    use protocol::protocol::AskForApproval;
    use protocol::protocol::CreditsSnapshot;
    use protocol::protocol::EventMsg;
    use protocol::protocol::GuardianAssessmentEvent;
    use protocol::protocol::GuardianAssessmentStatus;
    use protocol::protocol::RateLimitSnapshot;
    use protocol::protocol::RateLimitWindow;
    use protocol::protocol::RolloutItem;
    use protocol::protocol::SessionSource;
    use protocol::protocol::ThreadSkill;
    use protocol::protocol::ThreadSkillKind;
    use protocol::protocol::ThreadSkillsUpdatedEvent;
    use protocol::protocol::TokenUsage;
    use protocol::protocol::TokenUsageInfo;
    use protocol::protocol::UserMessageEvent;
    use serde_json::json;
    use tempfile::TempDir;
    use thread_service::ThreadService;
    use thread_service_api::LiveThreadDisplaySnapshot;
    use thread_service_api::LiveThreadInfo;
    use thread_service_api::LiveThreadPresentationSnapshot;
    use thread_service_api::LiveThreadSnapshot;
    use thread_service_api::ThreadConfigSnapshot;
    use tokio::sync::Mutex;
    use tokio::sync::mpsc;

    fn new_thread_state() -> Arc<Mutex<ThreadState>> {
        Arc::new(Mutex::new(ThreadState::default()))
    }

    const TEST_TURN_COMPLETED_AT: i64 = 1_716_000_456;
    const TEST_TURN_DURATION_MS: i64 = 1_234;

    async fn recv_broadcast_message(
        rx: &mut mpsc::Receiver<OutgoingEnvelope>,
    ) -> Result<OutgoingMessage> {
        let envelope = rx
            .recv()
            .await
            .ok_or_else(|| anyhow!("should send one message"))?;
        match envelope {
            OutgoingEnvelope::Broadcast { message } => Ok(message),
            OutgoingEnvelope::ToConnection { message, .. } => Ok(message),
        }
    }

    fn test_outgoing(tx: mpsc::Sender<OutgoingEnvelope>) -> ThreadScopedOutgoingMessageSender {
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            codex_analytics::AnalyticsEventsClient::disabled(),
        ));
        ThreadScopedOutgoingMessageSender::new(outgoing, vec![ConnectionId(1)], ThreadId::new())
    }

    #[test]
    fn rollback_response_uses_authoritative_live_snapshots() -> Result<()> {
        let thread_id = ThreadId::from_string("00000000-0000-0000-0000-000000000789")?;
        let created_at = Utc::now();
        let display_items = vec![
            RolloutItem::EventMsg(EventMsg::UserMessage(UserMessageEvent {
                message: "before rollback".to_string(),
                images: None,
                local_images: Vec::new(),
                skills: Vec::new(),
                text_elements: Vec::new(),
            })),
            RolloutItem::EventMsg(EventMsg::AgentMessage(AgentMessageEvent {
                message: "after rollback".to_string(),
                phase: None,
                memory_citation: None,
            })),
        ];
        let live_snapshot = LiveThreadSnapshot {
            info: LiveThreadInfo {
                session_id: thread_id.into(),
                rollout_path: None,
            },
            config_snapshot: ThreadConfigSnapshot {
                model: "gpt-5".to_string(),
                model_provider_id: "openai".to_string(),
                service_tier: None,
                approval_policy: AskForApproval::OnRequest,
                approvals_reviewer: protocol::config_types::ApprovalsReviewer::User,
                permission_profile: protocol::models::PermissionProfile::Disabled,
                active_permission_profile: None,
                cwd: test_path_buf("/tmp").abs(),
                workspace_roots: Vec::new(),
                profile_workspace_roots: Vec::new(),
                ephemeral: false,
                reasoning_effort: None,
                personality: None,
                session_source: SessionSource::Cli,
                root_agent_path: None,
                root_agent_role: None,
                thread_source: None,
            },
        };
        let display_snapshot = LiveThreadDisplaySnapshot {
            items: display_items,
            presentation: LiveThreadPresentationSnapshot {
                preview: "live preview".to_string(),
                name: Some("Rollback thread".to_string()),
                created_at: created_at.timestamp(),
                updated_at: created_at.timestamp(),
                cli_version: "0.0.0".to_string(),
                ..Default::default()
            },
            ..Default::default()
        };

        let response = thread_rollback_response_from_live_snapshots(
            thread_id,
            &live_snapshot,
            &display_snapshot,
            ThreadLifecycleStatus::Active {
                active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
            },
        );

        assert_eq!(response.thread.id, thread_id.to_string());
        assert_eq!(response.thread.path, None);
        assert_eq!(response.thread.preview, "live preview");
        assert_eq!(response.thread.name.as_deref(), Some("Rollback thread"));
        assert_eq!(
            response.thread.lifecycle_status,
            ThreadLifecycleStatus::Active {
                active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running],
            }
        );
        assert_eq!(response.thread.turns.len(), 1);
        assert_eq!(response.thread.turns[0].items.len(), 2);
        Ok(())
    }

    fn turn_complete_event(turn_id: &str) -> TurnCompleteEvent {
        TurnCompleteEvent {
            turn_id: turn_id.to_string(),
            last_agent_message: None,
            completed_at: Some(TEST_TURN_COMPLETED_AT),
            duration_ms: Some(TEST_TURN_DURATION_MS),
            time_to_first_token_ms: None,
        }
    }

    fn turn_aborted_event(turn_id: &str) -> TurnAbortedEvent {
        TurnAbortedEvent {
            turn_id: Some(turn_id.to_string()),
            reason: protocol::protocol::TurnAbortReason::Interrupted,
            completed_at: Some(TEST_TURN_COMPLETED_AT),
            duration_ms: Some(TEST_TURN_DURATION_MS),
        }
    }

    fn command_execution_completion_item(command: &str) -> CommandExecutionCompletionItem {
        CommandExecutionCompletionItem {
            command: command.to_string(),
            cwd: test_path_buf("/tmp").abs(),
            command_actions: vec![V2ParsedCommand::Unknown {
                command: command.to_string(),
            }],
        }
    }

    fn guardian_command_assessment(
        id: &str,
        turn_id: &str,
        status: GuardianAssessmentStatus,
    ) -> GuardianAssessmentEvent {
        let (risk_level, user_authorization, rationale) = match status {
            GuardianAssessmentStatus::InProgress => (None, None, None),
            GuardianAssessmentStatus::Approved => (
                Some(protocol::protocol::GuardianRiskLevel::Low),
                Some(protocol::protocol::GuardianUserAuthorization::High),
                Some("looks safe".to_string()),
            ),
            GuardianAssessmentStatus::Denied => (
                Some(protocol::protocol::GuardianRiskLevel::High),
                Some(protocol::protocol::GuardianUserAuthorization::Low),
                Some("too risky".to_string()),
            ),
            GuardianAssessmentStatus::TimedOut => {
                (None, None, Some("review timed out".to_string()))
            }
            GuardianAssessmentStatus::Aborted => (None, None, None),
        };
        GuardianAssessmentEvent {
            id: format!("review-{id}"),
            target_item_id: Some(id.to_string()),
            turn_id: turn_id.to_string(),
            started_at_ms: 1_000,
            completed_at_ms: (!matches!(status, GuardianAssessmentStatus::InProgress))
                .then_some(1_042),
            status,
            risk_level,
            user_authorization,
            rationale,
            decision_source: if matches!(status, GuardianAssessmentStatus::InProgress) {
                None
            } else {
                Some(protocol::protocol::GuardianAssessmentDecisionSource::Agent)
            },
            action: serde_json::from_value(json!({
                "type": "command",
                "source": "shell",
                "command": format!("rm -f /tmp/{id}.sqlite"),
                "cwd": test_path_buf("/tmp"),
            }))
            .expect("guardian action"),
        }
    }

    struct GuardianAssessmentTestContext {
        conversation_id: ThreadId,
        thread_service: Arc<ThreadService>,
        outgoing: ThreadScopedOutgoingMessageSender,
        thread_state: Arc<Mutex<ThreadState>>,
        thread_watch_manager: ThreadWatchManager,
    }

    impl GuardianAssessmentTestContext {
        async fn apply_guardian_assessment_event(&self, assessment: GuardianAssessmentEvent) {
            let event_turn_id = assessment.turn_id.clone();
            apply_bespoke_event_handling(
                Event {
                    id: event_turn_id,
                    msg: EventMsg::GuardianAssessment(assessment),
                },
                self.conversation_id,
                self.thread_service.clone(),
                self.thread_service.clone(),
                self.thread_service.clone(),
                self.thread_service.clone(),
                self.thread_service.clone(),
                self.thread_service.clone(),
                self.outgoing.clone(),
                self.thread_state.clone(),
                self.thread_watch_manager.clone(),
                Arc::new(tokio::sync::Semaphore::new(/*permits*/ 1)),
            )
            .await;
        }
    }

    #[test]
    fn post_turn_runtime_status_flags_discard_stale_active_after_turn_complete() {
        assert_eq!(
            post_turn_runtime_status_flags(ThreadRuntimeStatus::Active),
            (false, false, false)
        );
        assert_eq!(
            post_turn_runtime_status_flags(ThreadRuntimeStatus::IdleWaitChild),
            (true, false, false)
        );
        assert_eq!(
            post_turn_runtime_status_flags(ThreadRuntimeStatus::IdleWaitCommand),
            (false, true, false)
        );
        assert_eq!(
            post_turn_runtime_status_flags(ThreadRuntimeStatus::IdleWaitEventSubscription),
            (false, false, true)
        );
    }

    #[tokio::test]
    async fn non_turn_fatal_errors_do_not_change_or_publish_lifecycle_status() -> Result<()> {
        let codex_home = TempDir::new()?;
        let config = load_default_config_for_test(&codex_home).await;
        let thread_service = Arc::new(
            thread_service::test_support::thread_service_with_models_provider_and_home(
                CodexAuth::create_dummy_chatgpt_auth_for_testing(),
                config.model_provider.clone(),
                config.codex_home.to_path_buf(),
                Arc::new(codex_exec_server::EnvironmentManager::default_for_tests()),
            ),
        );
        let thread_service::NewThread {
            thread_id: conversation_id,
            thread: _,
            ..
        } = thread_service.start_thread(config).await?;
        let thread_state = new_thread_state();
        let (tx, mut rx) = mpsc::channel(CHANNEL_CAPACITY);
        let outgoing = Arc::new(OutgoingMessageSender::new(
            tx,
            codex_analytics::AnalyticsEventsClient::disabled(),
        ));
        let thread_watch_manager = ThreadWatchManager::new_with_outgoing(outgoing.clone());
        let outgoing =
            ThreadScopedOutgoingMessageSender::new(outgoing, vec![ConnectionId(1)], conversation_id);

        thread_watch_manager
            .note_turn_started(&conversation_id.to_string())
            .await;
        match recv_broadcast_message(&mut rx).await? {
            OutgoingMessage::AppServerNotification(ServerNotification::ThreadStatusChanged(
                notification,
            )) => {
                assert_eq!(
                    notification.lifecycle_status,
                    ThreadLifecycleStatus::Active {
                        active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running,],
                    }
                );
            }
            other => bail!("expected initial thread/status/changed notification, got {other:?}"),
        }

        for (message, codex_error_info) in [
            ("rollback failed", CoreCodexErrorInfo::ThreadRollbackFailed),
            (
                "cannot steer review",
                CoreCodexErrorInfo::ActiveTurnNotSteerable {
                    turn_kind: protocol::protocol::NonSteerableTurnKind::Review,
                },
            ),
        ] {
            apply_bespoke_event_handling(
                Event {
                    id: "turn-1".to_string(),
                    msg: EventMsg::Error(protocol::protocol::ErrorEvent {
                        message: message.to_string(),
                        codex_error_info: Some(codex_error_info),
                    }),
                },
                conversation_id,
                thread_service.clone(),
                thread_service.clone(),
                thread_service.clone(),
                thread_service.clone(),
                thread_service.clone(),
                thread_service.clone(),
                outgoing.clone(),
                thread_state.clone(),
                thread_watch_manager.clone(),
                Arc::new(tokio::sync::Semaphore::new(/*permits*/ 1)),
            )
            .await;

            assert_eq!(
                thread_watch_manager
                    .loaded_status_for_thread(&conversation_id.to_string())
                    .await,
                ThreadLifecycleStatus::Active {
                    active_flags: vec![app_server_protocol::ThreadLifecycleActiveFlag::Running,],
                }
            );
            assert!(
                rx.try_recv().is_err(),
                "{message} should not publish a lifecycle or error notification"
            );
        }

        Ok(())
    }

mod guardian;
mod permissions;
mod runtime_events;
