use super::*;
use crate::compact::InitialContextInjection;
use crate::environment_selection::ResolvedTurnEnvironments;
use crate::guardian::GUARDIAN_REVIEWER_NAME;
use crate::test_support::DisabledToolServiceForTests;
use crate::test_support::create_model_provider_for_tests_with_provider_auth;
use config_types::ConfigLayerSource;
use exec_server::EnvironmentManager;
use features::Feature;
use login::AuthManager;
use login::AuthMethod;
use model_service_api::ModelProviderInfo;
use config_service::ConfigLayerEntry;
use config_service::ConfigRequirements;
use config_service::ConfigRequirementsToml;
use core_test_support::PathExt;
use core_test_support::TempDirExt;
use core_test_support::codex_linux_sandbox_exe_or_skip;
use core_test_support::responses::ev_assistant_message;
use core_test_support::responses::ev_completed;
use core_test_support::responses::ev_response_created;
use core_test_support::responses::mount_response_once;
use core_test_support::responses::mount_sse_once;
use core_test_support::responses::sse;
use core_test_support::responses::sse_response;
use core_test_support::responses::start_mock_server;
use permissions_service::ExecPolicyManager;
use permissions_service_api::Decision;
use permissions_service_api::Evaluation;
use permissions_service_api::RuleMatch;
use plugin_service::PluginsManager;
use pretty_assertions::assert_eq;
use protocol::config_types::ApprovalsReviewer;
use protocol::models::AdditionalPermissionProfile as PermissionProfile;
use protocol::models::ContentItem;
use protocol::models::NetworkPermissions;
use protocol::models::ResponseItem;
use protocol::models::SandboxPermissions;
use protocol::protocol::AskForApproval;
use protocol::request_permissions::PermissionGrantScope;
use protocol::request_permissions::RequestPermissionProfile;
use protocol::request_permissions::RequestPermissionsArgs;
use protocol::request_permissions::RequestPermissionsResponse;
use skill_service::SkillService;
use std::fs;
use std::sync::Arc;
use std::time::Duration;
use tempfile::tempdir;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

/// Replace the disabled test tool service with a real one so tests that
/// exercise `dispatch_exec_command_via_tool_service` actually run the
/// `exec_command` tool instead of hitting the stub's dispatch error.
fn install_real_tool_service(
    session: &mut crate::session::session::Session,
    turn: &TurnContext,
) {
    let runtime = std::sync::Weak::<crate::ThreadService>::new();
    session.services.tool_service = Arc::new(tool_service::ToolService::new(
        Arc::clone(&session.services.approval_service),
        Arc::clone(&session.services.command_service_api),
        Arc::clone(&session.services.goal_service),
        Arc::clone(&session.services.mcp_service),
        Arc::new(permissions_service::PermissionsService),
        Arc::new(workflow::WorkflowService::new(
            turn.config.codex_home.clone(),
            runtime.clone(),
        )),
        runtime,
    ));
}

/// Arc-wrap a fixture session/turn and wire the weak self/session references
/// that the real tool dispatch path reaches through, mirroring a live session.
fn arc_session_and_turn(
    session: crate::session::session::Session,
    mut turn: TurnContext,
) -> (Arc<crate::session::session::Session>, Arc<TurnContext>) {
    let session = Arc::new(session);
    let _ = session.self_weak.set(Arc::downgrade(&session));
    turn.session = Arc::downgrade(&session);
    let turn = Arc::new(turn);
    let _ = turn.self_weak.set(Arc::downgrade(&turn));
    (session, turn)
}

/// Give `session` a live `ThreadService`-backed `AgentControl`.
///
/// The default fixtures use `AgentControl::default()`, a dead weak handle, so
/// spawning a guardian review subagent is silently dropped and the review times
/// out. The manager is parked in the session's typed extension data so it stays
/// alive for the test.
fn attach_live_agent_control(
    session: &mut crate::session::session::Session,
    config: &crate::config::Config,
    base_url: &str,
) {
    let manager = crate::ThreadService::with_models_provider_and_home_for_tests(
        AuthMethod::from_api_key("Test API Key"),
        ModelProviderInfo::create_openai_provider(Some(format!("{base_url}/v1"))),
        crate::test_support::model_provider_factory_for_tests(),
        config.codex_home.to_path_buf(),
        Arc::new(EnvironmentManager::default_for_tests()),
    );
    session.services.agent_control = manager.agent_control();
    session
        .services
        .session_extension_data
        .insert(Arc::new(manager));
}

#[tokio::test]
async fn request_permissions_routes_to_guardian_when_reviewer_is_enabled() {
    let server = start_mock_server().await;
    let guardian_request_log = mount_sse_once(
        &server,
        sse(vec![
            ev_response_created("resp-guardian"),
            ev_assistant_message(
                "msg-guardian",
                &serde_json::json!({
                    "risk_level": "low",
                    "user_authorization": "high",
                    "outcome": "allow",
                    "rationale": "The request grants narrowly scoped network access for this turn.",
                })
                .to_string(),
            ),
            ev_completed("resp-guardian"),
        ]),
    )
    .await;

    let (mut session, mut turn_context_raw) = make_session_and_context().await;
    attach_live_agent_control(&mut session, &turn_context_raw.config, &server.uri());
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnRequest)
        .expect("test setup should allow updating approval policy");
    turn_context_raw
        .features
        .enable(Feature::GuardianApproval)
        .expect("test setup should allow enabling guardian approvals");
    let mut config = (*turn_context_raw.config).clone();
    config.approvals_reviewer = ApprovalsReviewer::AutoReview;
    config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
    config.model_provider.supports_websockets = false;
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let config = Arc::new(config);
    session.services.model_service = super::build_test_model_service_for_config(
        config.as_ref(),
        turn_context_raw.provider.auth_manager(),
        Arc::clone(&session.services.model_provider_factory),
    );
    turn_context_raw.config = Arc::clone(&config);
    turn_context_raw.provider = create_model_provider_for_tests_with_provider_auth(
        config.model_provider.clone(),
        turn_context_raw.provider.auth_manager(),
    );
    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);
    crate::session::tests::register_active_turn_for_test(&session, &turn_context).await;

    let requested_permissions = RequestPermissionProfile {
        network: Some(NetworkPermissions {
            enabled: Some(true),
        }),
        ..RequestPermissionProfile::default()
    };
    let response = tokio::time::timeout(
        Duration::from_secs(45),
        session.request_permissions(
            &turn_context,
            "perm-call-1".to_string(),
            RequestPermissionsArgs {
                reason: Some("need network".to_string()),
                permissions: requested_permissions.clone(),
            },
            CancellationToken::new(),
        ),
    )
    .await
    .expect("request_permissions should not wait for a client approval");

    assert_eq!(
        response,
        Some(RequestPermissionsResponse {
            permissions: requested_permissions.clone(),
            scope: PermissionGrantScope::Turn,
            strict_auto_review: false,
        })
    );
    assert_eq!(
        session.granted_turn_permissions().await,
        Some(requested_permissions.into())
    );

    let guardian_request = guardian_request_log.single_request();
    assert_eq!(guardian_request.path(), "/v1/responses");
    assert!(guardian_request.body_contains_text("request_permissions"));
    assert!(guardian_request.body_contains_text("need network"));
}

#[tokio::test]
async fn request_permissions_guardian_review_stops_when_cancelled() {
    let server = start_mock_server().await;
    let _guardian_request_log = mount_response_once(
        &server,
        sse_response(sse(vec![ev_response_created("resp-guardian-delayed")]))
            .set_delay(Duration::from_secs(60)),
    )
    .await;

    let (session, turn_context, rx_event) = make_session_and_context_with_rx().await;
    let mut session = Arc::try_unwrap(session).unwrap_or_else(|_| panic!("single session ref"));
    // Re-wrapping below in `arc_session_and_turn` creates a new `Arc`, so clear
    // the fixture's now-stale weak self-reference to let it be re-established.
    let _ = std::mem::take(&mut session.self_weak);
    let mut turn_context_raw =
        Arc::try_unwrap(turn_context).unwrap_or_else(|_| panic!("single turn context ref"));
    attach_live_agent_control(&mut session, &turn_context_raw.config, &server.uri());
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnRequest)
        .expect("test setup should allow updating approval policy");
    turn_context_raw
        .features
        .enable(Feature::GuardianApproval)
        .expect("test setup should allow enabling guardian approvals");
    let mut config = (*turn_context_raw.config).clone();
    config.approvals_reviewer = ApprovalsReviewer::AutoReview;
    config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
    config.model_provider.supports_websockets = false;
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let config = Arc::new(config);
    session.services.model_service = super::build_test_model_service_for_config(
        config.as_ref(),
        turn_context_raw.provider.auth_manager(),
        Arc::clone(&session.services.model_provider_factory),
    );
    turn_context_raw.config = Arc::clone(&config);
    turn_context_raw.provider = create_model_provider_for_tests_with_provider_auth(
        config.model_provider.clone(),
        turn_context_raw.provider.auth_manager(),
    );
    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);
    crate::session::tests::register_active_turn_for_test(&session, &turn_context).await;

    let requested_permissions = RequestPermissionProfile {
        network: Some(NetworkPermissions {
            enabled: Some(true),
        }),
        ..RequestPermissionProfile::default()
    };
    let cancellation_token = CancellationToken::new();
    let request_handle = tokio::spawn({
        let session = Arc::clone(&session);
        let turn_context = Arc::clone(&turn_context);
        let requested_permissions = requested_permissions.clone();
        let cancellation_token = cancellation_token.clone();
        async move {
            session
                .request_permissions(
                    &turn_context,
                    "perm-call-cancelled".to_string(),
                    RequestPermissionsArgs {
                        reason: Some("need network".to_string()),
                        permissions: requested_permissions,
                    },
                    cancellation_token,
                )
                .await
        }
    });

    timeout(Duration::from_secs(5), async {
        loop {
            let event = rx_event.recv().await.expect("event channel should be open");
            if matches!(
                event.msg,
                protocol::protocol::EventMsg::GuardianAssessment(_)
            ) {
                break;
            }
        }
    })
    .await
    .expect("guardian review should start before cancellation");

    cancellation_token.cancel();

    let response = timeout(Duration::from_secs(5), request_handle)
        .await
        .expect("request_permissions should stop when cancelled")
        .expect("request_permissions task should not panic");
    assert_eq!(response, None);
    assert_eq!(session.granted_turn_permissions().await, None);
}

#[tokio::test]
async fn guardian_allows_exec_command_additional_permissions_requests_past_policy_validation() {
    let server = start_mock_server().await;
    let _request_log = mount_sse_once(
        &server,
        sse(vec![
            ev_response_created("resp-guardian"),
            ev_assistant_message(
                "msg-guardian",
                &serde_json::json!({
                    "risk_level": "low",
                    "user_authorization": "high",
                    "outcome": "allow",
                    "rationale": "The request only widens permissions for a benign local echo command.",
                })
                .to_string(),
            ),
            ev_completed("resp-guardian"),
        ]),
    )
    .await;

    let (mut session, mut turn_context_raw) = make_session_and_context().await;
    install_real_tool_service(&mut session, &turn_context_raw);
    session.services.sandbox_runtime =
        Arc::new(crate::test_support::PassthroughSandboxRuntime);
    turn_context_raw.codex_linux_sandbox_exe = codex_linux_sandbox_exe_or_skip!();
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnRequest)
        .expect("test setup should allow updating approval policy");
    turn_context_raw
        .features
        .enable(Feature::GuardianApproval)
        .expect("test setup should allow enabling guardian approvals");
    session
        .features
        .enable(Feature::ExecPermissionApprovals)
        .expect("test setup should allow enabling request permissions");
    turn_context_raw.permission_profile = protocol::models::PermissionProfile::Disabled;
    let mut config = (*turn_context_raw.config).clone();
    config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let config = Arc::new(config);
    session.services.model_service = super::build_test_model_service_for_config(
        config.as_ref(),
        turn_context_raw.provider.auth_manager(),
        Arc::clone(&session.services.model_provider_factory),
    );
    turn_context_raw.config = Arc::clone(&config);
    turn_context_raw.provider = create_model_provider_for_tests_with_provider_auth(
        config.model_provider.clone(),
        turn_context_raw.provider.auth_manager(),
    );
    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);
    // The session fixture's cwd is a dropped TempDir; use a live workdir so the
    // real exec spawn has an existing cwd.
    let workdir_dir = tempdir().expect("workdir");
    #[allow(deprecated)]
    let workdir = Some(workdir_dir.path().to_string_lossy().to_string());
    let output = super::dispatch_exec_command_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        "test-call",
        serde_json::json!({
            "cmd": "echo hi",
            "workdir": workdir,
            "sandbox_permissions": SandboxPermissions::WithAdditionalPermissions,
            "additional_permissions": PermissionProfile {
                network: Some(NetworkPermissions {
                    enabled: Some(true),
                }),
                file_system: None,
            },
            "justification": Some("test"),
        }),
    )
    .await;
    let output = output.expect("expected Ok result");
    assert!(output.contains("hi"));
}

#[tokio::test]
async fn strict_auto_review_turn_grant_forces_guardian_for_exec_command_policy_skip() {
    let server = start_mock_server().await;
    let guardian_request_log = mount_sse_once(
        &server,
        sse(vec![
            ev_response_created("resp-guardian"),
            ev_assistant_message(
                "msg-guardian",
                &serde_json::json!({
                    "risk_level": "low",
                    "user_authorization": "high",
                    "outcome": "allow",
                    "rationale": "The command stays within the strict turn permission grant.",
                })
                .to_string(),
            ),
            ev_completed("resp-guardian"),
        ]),
    )
    .await;

    let (mut session, mut turn_context_raw) = make_session_and_context().await;
    install_real_tool_service(&mut session, &turn_context_raw);
    session.services.sandbox_runtime =
        Arc::new(crate::test_support::PassthroughSandboxRuntime);
    attach_live_agent_control(&mut session, &turn_context_raw.config, &server.uri());
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnFailure)
        .expect("test setup should allow updating approval policy");
    turn_context_raw.permission_profile = protocol::models::PermissionProfile::Disabled;
    let mut config = (*turn_context_raw.config).clone();
    config.approvals_reviewer = ApprovalsReviewer::User;
    config.model_provider.base_url = Some(format!("{}/v1", server.uri()));
    // The mock server only serves the HTTP/SSE Responses endpoint; leaving
    // websockets on makes the guardian request fail before it reaches the mock.
    config.model_provider.supports_websockets = false;
    config.model_providers.insert(
        config.model_provider_id.clone(),
        config.model_provider.clone(),
    );
    let config = Arc::new(config);
    session.services.model_service = super::build_test_model_service_for_config(
        config.as_ref(),
        turn_context_raw.provider.auth_manager(),
        Arc::clone(&session.services.model_provider_factory),
    );
    turn_context_raw.config = Arc::clone(&config);
    turn_context_raw.provider = create_model_provider_for_tests_with_provider_auth(
        config.model_provider.clone(),
        turn_context_raw.provider.auth_manager(),
    );
    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);
    // The strict turn grant is recorded on the live active turn, so the
    // session must own a registered task for this exact turn before granting.
    crate::session::tests::register_active_turn_for_test(&session, &turn_context).await;
    let originating_turn_state = {
        let active = session.active_turn.lock().await;
        Arc::clone(
            &active
                .as_ref()
                .expect("active turn registered above")
                .turn_state,
        )
    };
    session
        .record_granted_request_permissions_for_turn(
            &RequestPermissionsResponse {
                permissions: RequestPermissionProfile {
                    network: Some(NetworkPermissions {
                        enabled: Some(true),
                    }),
                    ..Default::default()
                },
                scope: PermissionGrantScope::Turn,
                strict_auto_review: true,
            },
            Some(&originating_turn_state),
        )
        .await;

    // The session fixture's cwd is a dropped TempDir; use a live workdir so the
    // real exec spawn has an existing cwd.
    let workdir_dir = tempdir().expect("workdir");
    #[allow(deprecated)]
    let workdir = Some(workdir_dir.path().to_string_lossy().to_string());
    let output = super::dispatch_exec_command_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        "strict-exec-command-call",
        serde_json::json!({
            "cmd": "echo hi",
            "workdir": workdir,
        }),
    )
    .await;
    let output = output.expect("expected Ok result");
    assert!(output.contains("hi"));
    // Exactly one review: the tool-layer approval must not be repeated by the
    // command layer once the strict turn grant already preapproved the command.
    let guardian_request = guardian_request_log.single_request();
    assert!(guardian_request.body_contains_text("echo hi"));
}

#[tokio::test]
async fn guardian_allows_unified_exec_additional_permissions_requests_past_policy_validation() {
    let (mut session, mut turn_context_raw) = make_session_and_context().await;
    install_real_tool_service(&mut session, &turn_context_raw);
    turn_context_raw
        .approval_policy
        .set(AskForApproval::OnRequest)
        .expect("test setup should allow updating approval policy");
    turn_context_raw
        .features
        .enable(Feature::GuardianApproval)
        .expect("test setup should allow enabling guardian approvals");
    session
        .features
        .enable(Feature::ExecPermissionApprovals)
        .expect("test setup should allow enabling request permissions");
    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);
    let resp = super::dispatch_exec_command_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        "exec-call",
        serde_json::json!({
            "cmd": "echo hi",
            "sandbox_permissions": SandboxPermissions::WithAdditionalPermissions,
            "justification": "need additional sandbox permissions",
        }),
    )
    .await;

    let Err(FunctionCallError::RespondToModel(output)) = resp else {
        panic!("expected validation error result");
    };

    assert_eq!(
        output,
        "missing `additional_permissions`; provide at least one of `network` or `file_system` when using `with_additional_permissions`"
    );
}

#[tokio::test]
async fn process_compacted_history_preserves_separate_guardian_developer_message() {
    let (session, mut turn_context) = make_session_and_context().await;
    let guardian_policy = crate::guardian::guardian_policy_prompt();
    let guardian_source =
        SessionSource::SubAgent(SubAgentSource::Other(GUARDIAN_REVIEWER_NAME.to_string()));

    {
        let mut state = session.state.lock().await;
        state.session_configuration.session_source = guardian_source.clone();
    }
    turn_context.session_source = guardian_source;
    turn_context.developer_instructions = Some(guardian_policy.clone());

    let assembled = session
        .build_fresh_compact_initial_context(&turn_context)
        .await
        .expect("guardian initial context");
    let guardian_section = assembled
        .initialization_display_item
        .sections
        .last()
        .expect("guardian section should be final");
    assert_eq!(guardian_section.text, guardian_policy);
    assert_eq!(guardian_section.kind, "other");
    assert!(guardian_section.structured.is_none());

    let refreshed = crate::compact::process_compacted_history(
        &session,
        &turn_context,
        vec![
            ResponseItem::Message {
                id: None,
                role: "developer".to_string(),
                content: vec![ContentItem::InputText {
                    text: "stale developer message".to_string(),
                }],
                phase: None,
            },
            ResponseItem::Message {
                id: None,
                role: "user".to_string(),
                content: vec![ContentItem::InputText {
                    text: "summary".to_string(),
                }],
                phase: None,
            },
        ],
        InitialContextInjection::BeforeLastUserMessage,
    )
    .await;

    let developer_messages = refreshed
        .iter()
        .filter_map(|item| match item {
            ResponseItem::Message { role, content, .. } if role == "developer" => {
                context_manager::content_items_to_text(content)
            }
            _ => None,
        })
        .collect::<Vec<_>>();

    assert!(
        !developer_messages
            .iter()
            .any(|message| message.contains("stale developer message"))
    );
    assert!(developer_messages.len() >= 2);
    assert_eq!(developer_messages.last(), Some(&guardian_policy));
}

#[tokio::test]
#[cfg(unix)]
#[expect(
    clippy::await_holding_invalid_type,
    reason = "test mutates active turn state directly to seed granted permissions"
)]
async fn exec_command_allows_sticky_turn_permissions_without_inline_request_permissions_feature() {
    let (mut session, turn_context_raw) = make_session_and_context().await;
    install_real_tool_service(&mut session, &turn_context_raw);
    session
        .features
        .enable(Feature::RequestPermissionsTool)
        .expect("test setup should allow enabling request permissions tool");
    *session.active_turn.lock().await = Some(ActiveTurn::default());
    {
        let mut active_turn = session.active_turn.lock().await;
        let active_turn = active_turn.as_mut().expect("active turn");
        let mut turn_state = active_turn.turn_state.lock().await;
        turn_state.record_granted_permissions(PermissionProfile {
            network: Some(NetworkPermissions {
                enabled: Some(true),
            }),
            ..Default::default()
        });
    }

    let (session, turn_context) = arc_session_and_turn(session, turn_context_raw);

    #[allow(deprecated)]
    let workdir = Some(turn_context.cwd.to_string_lossy().to_string());
    let resp = super::dispatch_exec_command_via_tool_service(
        Arc::clone(&session),
        Arc::clone(&turn_context),
        "sticky-turn-grant",
        serde_json::json!({
            "cmd": "echo hi",
            "workdir": workdir,
        }),
    )
    .await;

    match resp {
        Ok(output) => {
            assert!(output.contains("hi"));
        }
        Err(FunctionCallError::RespondToModel(output)) => {
            assert!(
                !output.contains("additional permissions are disabled"),
                "sticky turn permissions should bypass inline validation: {output}"
            );
        }
        Err(err) => panic!("unexpected error: {err:?}"),
    }
}

#[tokio::test]
async fn guardian_subagent_does_not_inherit_parent_exec_policy_rules() {
    let codex_home = tempdir().expect("create codex home");
    let project_dir = tempdir().expect("create project dir");
    let rules_dir = project_dir.path().join("rules");
    fs::create_dir_all(&rules_dir).expect("create rules dir");
    fs::write(
        rules_dir.join("deny.rules"),
        r#"prefix_rule(pattern=["rm"], decision="forbidden")"#,
    )
    .expect("write policy file");

    let mut config = build_test_config(codex_home.path()).await;
    config.cwd = project_dir.abs();
    config.config_layer_stack = ConfigLayerStack::new(
        vec![ConfigLayerEntry::new(
            ConfigLayerSource::Project {
                dot_codex_folder: project_dir.path().abs(),
            },
            toml::Value::Table(Default::default()),
        )],
        ConfigRequirements::default(),
        ConfigRequirementsToml::default(),
    )
    .expect("config layer stack");

    let command = [vec!["rm".to_string()]];
    let parent_exec_policy = ExecPolicyManager::load(
        &config.config_layer_stack,
        &permissions_service::StarlarkExecPolicyLoader,
    )
    .await
    .expect("load parent exec policy");
    assert_eq!(
        parent_exec_policy
            .current()
            .check_multiple(command.iter(), &|_| Decision::Allow),
        Evaluation {
            decision: Decision::Forbidden,
            matched_rules: vec![RuleMatch::PrefixRuleMatch {
                matched_prefix: vec!["rm".to_string()],
                decision: Decision::Forbidden,
                resolved_program: None,
                justification: None,
            }],
        }
    );

    let auth_manager = AuthManager::from_auth_for_testing(AuthMethod::from_api_key("Test API Key"));
    let auth_runtime: auth_types::SharedAuthRuntime = auth_manager.clone();
    let provider_auth_manager = login::model_provider_auth_manager(Some(auth_manager));
    let plugins_manager = Arc::new(PluginsManager::new(config.codex_home.to_path_buf()));
    let skill_service = Arc::new(SkillService::new(
        config.codex_home.clone(),
        /*bundled_skills_enabled*/ true,
    ));
    let thread_store = Arc::new(thread_store::LocalThreadStore::new(
        thread_store::LocalThreadStoreConfig::from_config(&config),
        /*state_db*/ None,
    ));

    let SpawnOk { codex, .. } = Codex::spawn(SpawnArgs {
        config,
        installation_id: "11111111-1111-4111-8111-111111111111".to_string(),
        terminal_type: "test-terminal".to_string(),
        auth_runtime,
        provider_auth_manager,
        model_transport_state: Arc::new(model_service::ModelTransportStateRegistry::default()),
        model_provider_factory: crate::test_support::model_provider_factory_for_tests(),
        api_runtime_factory: Arc::new(model_service::DefaultApiRuntimeFactory::default()),
        session_telemetry_factory: Arc::new(otel::OtelSessionTelemetryFactory),
        memory_tool_developer_instructions_provider: Arc::new(
            memory_service_api::DisabledMemoryToolDeveloperInstructionsProvider,
        ),
        hook_runtime_factory: Arc::new(hooks_api::DisabledHookRuntimeFactory),
        sandbox_runtime: Arc::new(sandboxing_api::DisabledSandboxRuntime),
        environment_manager: Arc::new(EnvironmentManager::default_for_tests()),
        skill_service,
        plugins_manager,
        mcp_service: Arc::new(mcp_service::McpService::new(Arc::new(
            approval_service::ApprovalService,
        ))),
        mcp_auth_runtime: Arc::new(mcp_service::DefaultMcpAuthRuntime),
        mcp_connection_runtime_factory: Arc::new(mcp_service::DefaultMcpConnectionRuntimeFactory),
        network_proxy_runtime_factory: Arc::new(
            network_proxy::DefaultNetworkProxyRuntimeFactory,
        ),
        command_service_api: Arc::new(command_service::CommandService::new()),
        extensions: extension_api::empty_extension_registry(),
        conversation_history: InitialHistory::New,
        session_source: SessionSource::SubAgent(SubAgentSource::Other(
            GUARDIAN_REVIEWER_NAME.to_string(),
        )),
        thread_source: None,
        root_thread_mode: None,
        root_agent_metadata: None,
        agent_control: AgentControl::default(),
        dynamic_tools: Vec::new(),
        persist_extended_history: false,
        metrics_service_name: None,
        inherited_shell_snapshot: None,
        inherited_exec_policy: Some(Arc::new(parent_exec_policy)),
        exec_policy_loader: Arc::new(crate::EmptyExecPolicyLoader),
        parent_rollout_thread_trace: rollout_trace::ThreadTraceContext::disabled(),
        user_shell_override: None,
        parent_trace: None,
        environment_selections: ResolvedTurnEnvironments {
            turn_environments: Vec::new(),
        },
        analytics_events_client: None,
        thread_store,
        state_db: None,
        live_thread_factory: Arc::new(thread_store::DefaultLiveThreadFactory),
        attestation_provider: None,
        active_event_subscriptions: Arc::new(crate::ActiveEventSubscriptionTracker::default()),
        openai_file_uploader: Arc::new(openai_files_api::DisabledOpenAiFileUploader),
        code_mode_service: Arc::new(code_mode_api::DisabledCodeModeRuntimeService),
        code_mode_runtime_factory: Arc::new(code_mode_api::DisabledCodeModeRuntimeFactory),
        approval_service: Arc::new(approval_service::ApprovalService),
        goal_service: Arc::new(goal_service::GoalService),
        tool_service: Arc::new(DisabledToolServiceForTests),
        startup_prewarm_policy: crate::StartupPrewarmPolicy::Schedule,
        spawn_id: None,
    })
    .await
    .expect("spawn guardian subagent");

    assert_eq!(
        codex
            .session
            .services
            .exec_policy
            .current()
            .check_multiple(command.iter(), &|_| Decision::Allow),
        Evaluation {
            decision: Decision::Allow,
            matched_rules: vec![RuleMatch::HeuristicsRuleMatch {
                command: vec!["rm".to_string()],
                decision: Decision::Allow,
            }],
        }
    );

    drop(codex);
}
